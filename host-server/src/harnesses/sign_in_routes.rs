use acpc_protocol::capabilities::HarnessLoginStatus;
use axum::extract::rejection::{JsonRejection, PathRejection};
use axum::extract::{Json, Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{delete, post};
use axum::{Extension, Router};
use serde::Deserialize;

use super::Harnesses;
use super::definitions::SignInUse;
use super::routes::{Scope, Settings, owner_and_harnesses};
use super::state::SignInPlace;
use super::strings::{NOT_AN_ANSWER, SIGN_IN_UNKNOWN};
use super::view::settings_of;
use crate::extract::{json_body, path_value};
use crate::hosted_auth::HostedAuth;
use crate::mutation::commit;
use crate::{ApiError, DetailedError};

const LONGEST_ANSWER: usize = 4096;

type Names = Result<Path<(String, String)>, PathRejection>;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Answer {
    text: String,
}

struct Asked {
    harnesses: Harnesses,
    place: SignInPlace,
}

impl Asked {
    async fn read(
        auth: &HostedAuth,
        headers: &HeaderMap,
        scope: Scope,
        names: Names,
    ) -> Result<Self, ApiError> {
        let (owner, harnesses) = owner_and_harnesses(auth, headers, scope).await?;
        let (harness, sign_in) = path_value(names)?;
        let asked = Self {
            place: SignInPlace::new(&owner, &harness, &sign_in),
            harnesses,
        };
        asked.definition()?;
        Ok(asked)
    }

    fn definition(&self) -> Result<&SignInUse, ApiError> {
        self.harnesses
            .sign_in_use(&self.place.harness, &self.place.sign_in)
            .ok_or_else(unknown)
    }
}

fn unknown() -> ApiError {
    ApiError(StatusCode::NOT_FOUND, SIGN_IN_UNKNOWN)
}

pub(super) fn routes() -> Router<HostedAuth> {
    Router::new()
        .route("/{harness}/sign-ins/{sign_in}", delete(sign_out))
        .route(
            "/{harness}/sign-ins/{sign_in}/attempt",
            post(start).get(look).delete(end),
        )
        .route("/{harness}/sign-ins/{sign_in}/answer", post(answer))
}

async fn start(
    State(auth): State<HostedAuth>,
    Extension(scope): Extension<Scope>,
    headers: HeaderMap,
    names: Names,
) -> Result<(StatusCode, Json<HarnessLoginStatus>), DetailedError> {
    let asked = Asked::read(&auth, &headers, scope, names).await?;
    let started = asked
        .harnesses
        .start_sign_in(asked.place.clone(), asked.definition()?);
    match started {
        Ok(status) => Ok((StatusCode::ACCEPTED, Json(status))),
        Err(error) => Err(DetailedError(StatusCode::CONFLICT, format!("{error:#}"))),
    }
}

async fn look(
    State(auth): State<HostedAuth>,
    Extension(scope): Extension<Scope>,
    headers: HeaderMap,
    names: Names,
) -> Result<Json<HarnessLoginStatus>, ApiError> {
    let asked = Asked::read(&auth, &headers, scope, names).await?;
    let status = asked.harnesses.sign_in_status(&asked.place);
    status.map(Json).ok_or_else(unknown)
}

async fn answer(
    State(auth): State<HostedAuth>,
    Extension(scope): Extension<Scope>,
    headers: HeaderMap,
    names: Names,
    body: Result<Json<Answer>, JsonRejection>,
) -> Result<StatusCode, ApiError> {
    let asked = Asked::read(&auth, &headers, scope, names).await?;
    let text = json_body(body)?.text.trim().to_owned();
    if text.is_empty() || text.len() > LONGEST_ANSWER || text.chars().any(char::is_control) {
        return Err(ApiError(StatusCode::BAD_REQUEST, NOT_AN_ANSWER));
    }
    asked
        .harnesses
        .answer_sign_in(&asked.place, text)
        .map(|()| StatusCode::ACCEPTED)
        .ok_or_else(unknown)
}

async fn end(
    State(auth): State<HostedAuth>,
    Extension(scope): Extension<Scope>,
    headers: HeaderMap,
    names: Names,
) -> Result<StatusCode, ApiError> {
    let asked = Asked::read(&auth, &headers, scope, names).await?;
    asked.harnesses.end_sign_in(&asked.place);
    Ok(StatusCode::NO_CONTENT)
}

async fn sign_out(
    State(auth): State<HostedAuth>,
    Extension(scope): Extension<Scope>,
    headers: HeaderMap,
    names: Names,
) -> Settings {
    let Asked { harnesses, place } = Asked::read(&auth, &headers, scope, names).await?;
    commit(async move {
        harnesses.forget_sign_in(&place).await?;
        Ok(Json(settings_of(&harnesses, &place.owner)))
    })
    .await
}
