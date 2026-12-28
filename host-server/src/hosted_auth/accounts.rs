use std::net::SocketAddr;
use std::time::Duration;

use axum::extract::rejection::JsonRejection;
use axum::extract::{ConnectInfo, Json, State};
use axum::http::header::{ORIGIN, RETRY_AFTER, SET_COOKIE};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use rust_i18n::t;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::time::Instant;

use super::people::Account;
use super::routes::{authenticate_session, session_cookie, unauthorized};
use super::strings::{
    CURRENT_PASSWORD_WRONG, LOG_NOT_SIGNED_IN, LOG_PASSWORD_CHANGED, LOG_SIGNED_IN,
    LOG_TOO_MANY_TRIES, NAME_OR_PASSWORD_WRONG, PASSWORD_NOT_CHECKED, PASSWORD_TOO_SHORT,
    RESPONSE_ENCODING_FAILED, TOO_MANY_TRIES, UNKNOWN_NAME,
};
use super::visitor::visitor_address;
use super::{HostedAuth, normalize_name, passwords, token};
use crate::extract::json_body;
use crate::mutation::commit;
use crate::{ApiError, server_log};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct SignInBody {
    name: String,
    password: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct NewPasswordBody {
    current: String,
    new: String,
}

pub(super) enum Refusal {
    Api(ApiError),
    TryAgainIn(Duration),
}

impl From<ApiError> for Refusal {
    fn from(error: ApiError) -> Self {
        Self::Api(error)
    }
}

impl IntoResponse for Refusal {
    fn into_response(self) -> Response {
        match self {
            Self::Api(error) => error.into_response(),
            Self::TryAgainIn(wait) => {
                let seconds = wait.as_millis().div_ceil(1000);
                let text = t!(TOO_MANY_TRIES, seconds = seconds).into_owned();
                (
                    StatusCode::TOO_MANY_REQUESTS,
                    [(RETRY_AFTER, seconds.to_string())],
                    text,
                )
                    .into_response()
            }
        }
    }
}

fn not_checked(_: anyhow::Error) -> ApiError {
    ApiError(StatusCode::INTERNAL_SERVER_ERROR, PASSWORD_NOT_CHECKED)
}

fn known_name(auth: &HostedAuth, name: Option<&str>) -> String {
    name.filter(|name| auth.people.account(name).is_some())
        .map_or_else(|| t!(UNKNOWN_NAME).into_owned(), str::to_owned)
}

pub(super) async fn sign_in(
    State(auth): State<HostedAuth>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    body: Result<Json<SignInBody>, JsonRejection>,
) -> Result<Response, Refusal> {
    let body = json_body(body)?;
    let visitor = visitor_address(peer, &headers);
    let from = visitor.unwrap_or_else(|| peer.ip()).to_string();
    let name = normalize_name(&body.name);
    let admitted = {
        let mut state = auth.state.lock().await;
        let now = Instant::now();
        state
            .admit_network(visitor, now)
            .and_then(|()| match &name {
                Some(name) => state.admit_name(name, now),
                None => Ok(()),
            })
    };
    admitted.map_err(|wait| {
        let name = known_name(&auth, name.as_deref());
        server_log::write_warning(&t!(LOG_TOO_MANY_TRIES, name = name, address = from), "");
        Refusal::TryAgainIn(wait)
    })?;
    let hash = name
        .as_deref()
        .and_then(|name| auth.people.account(name))
        .map(|account| account.password_hash);
    let is_right = auth
        .passwords
        .is_right(hash.clone(), body.password)
        .await
        .map_err(not_checked)?;
    let Some(name) = name.clone().filter(|_| is_right) else {
        let name = known_name(&auth, name.as_deref());
        server_log::write_warning(&t!(LOG_NOT_SIGNED_IN, name = name, address = from), "");
        return Err(ApiError(StatusCode::UNAUTHORIZED, NAME_OR_PASSWORD_WRONG).into());
    };
    if auth
        .people
        .account(&name)
        .map(|account| account.password_hash)
        != hash
    {
        return Err(ApiError(StatusCode::UNAUTHORIZED, NAME_OR_PASSWORD_WRONG).into());
    }
    auth.state.lock().await.forget_tries_for(&name);
    server_log::write_event(&t!(LOG_SIGNED_IN, name = name, address = from));
    Ok(signed_in(&auth, &name, &headers)?)
}

fn signed_in(auth: &HostedAuth, name: &str, headers: &HeaderMap) -> Result<Response, ApiError> {
    let account = auth.people.account(name).ok_or_else(unauthorized)?;
    let session_token = token::sign_session(&auth.signing_key, name, account.password_mark())
        .map_err(|_| unauthorized())?;
    let cookie = session_cookie(&session_token)
        .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, RESPONSE_ENCODING_FAILED))?;
    let is_native = headers
        .get("x-acpc-client")
        .and_then(|value| value.to_str().ok())
        == Some("native")
        && !headers.contains_key(ORIGIN);
    let body = if is_native {
        json!({"name":name,"token":session_token})
    } else {
        identity(auth, name)
    };
    let mut response = (StatusCode::OK, Json(body)).into_response();
    response.headers_mut().insert(SET_COOKIE, cookie);
    Ok(response)
}

pub(super) fn identity(auth: &HostedAuth, name: &str) -> Value {
    if auth.people.is_admin(name) {
        json!({"name":name,"admin":true})
    } else {
        json!({"name":name})
    }
}

pub(super) async fn change_password(
    State(auth): State<HostedAuth>,
    headers: HeaderMap,
    body: Result<Json<NewPasswordBody>, JsonRejection>,
) -> Result<Response, Refusal> {
    let name = authenticate_session(&auth, &headers).await?.subject;
    let body = json_body(body)?;
    let admitted = auth.state.lock().await.admit_name(&name, Instant::now());
    admitted.map_err(Refusal::TryAgainIn)?;
    let hash = auth
        .people
        .account(&name)
        .map(|account| account.password_hash);
    let is_right = auth
        .passwords
        .is_right(hash, body.current)
        .await
        .map_err(not_checked)?;
    if !is_right {
        return Err(ApiError(StatusCode::FORBIDDEN, CURRENT_PASSWORD_WRONG).into());
    }
    let changing = auth.clone();
    let of = name.clone();
    commit(async move { changing.set_password(&of, body.new).await }).await?;
    Ok(signed_in(&auth, &name, &headers)?)
}

impl HostedAuth {
    pub(crate) async fn set_password(&self, name: &str, password: String) -> Result<(), ApiError> {
        if !passwords::is_long_enough(&password) {
            return Err(ApiError(StatusCode::BAD_REQUEST, PASSWORD_TOO_SHORT));
        }
        let password_hash = self.passwords.hash(password).await.map_err(not_checked)?;
        let now = jsonwebtoken::get_current_timestamp();
        let account = Account {
            password_hash,
            added_at: self
                .people
                .account(name)
                .map_or(now, |account| account.added_at),
        };
        self.catalog
            .server_records()?
            .keep_account(name, &account)
            .await?;
        self.people.keep(name.to_owned(), account);
        self.state.lock().await.end_all_of(name);
        server_log::write_event(&t!(LOG_PASSWORD_CHANGED, name = name));
        Ok(())
    }
}
