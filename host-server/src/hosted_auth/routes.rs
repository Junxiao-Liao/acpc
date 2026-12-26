use std::net::SocketAddr;
use std::time::Duration;

use axum::extract::rejection::JsonRejection;
use axum::extract::{ConnectInfo, DefaultBodyLimit, Json, State};
use axum::http::header::{AUTHORIZATION, CACHE_CONTROL, COOKIE, HOST, ORIGIN, SET_COOKIE};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::{Router, body::Body, extract::Request};
use futures_util::StreamExt;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::time::{Instant, timeout};

use super::HostedAuth;
use super::config::normalize_email;
use super::delivery::OtpDelivery;
use super::state::ChallengeInspection;
use super::strings::RESPONSE_ENCODING_FAILED;
use super::token;
use crate::extract::json_body;
use crate::strings::{INVALID_HOST, INVALID_ORIGIN, UNAUTHORIZED};
use crate::{ApiError, MESSAGE_BODY_BYTES};

const UNREAD_BODY: Duration = Duration::from_secs(30);
const COOKIE_NAME: &str = "__Host-acpc";
const CLEAR_COOKIE: &str = "__Host-acpc=; Path=/; Secure; HttpOnly; SameSite=Lax; Max-Age=0";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct OtpRequestBody {
    email: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct OtpVerifyBody {
    email: String,
    code: String,
}

const SIGN_IN_BODY_BYTES: usize = 64 * 1024;

pub(crate) fn router(auth: HostedAuth) -> Router {
    sign_in_routes()
        .merge(signed_in_routes(&auth))
        .route_layer(middleware::from_fn_with_state(
            auth.clone(),
            authorize_hosted,
        ))
        .with_state(auth)
}

fn sign_in_routes() -> Router<HostedAuth> {
    Router::new()
        .route("/api/auth/otp/request", axum::routing::post(request_otp))
        .route("/api/auth/otp/verify", axum::routing::post(verify_otp))
        .route("/api/auth/session", axum::routing::get(session))
        .route("/api/auth/logout", axum::routing::post(logout))
        .layer(DefaultBodyLimit::max(SIGN_IN_BODY_BYTES))
}

fn signed_in_routes(auth: &HostedAuth) -> Router<HostedAuth> {
    let router = crate::remote_works::router()
        .merge(crate::hosted_live::router())
        .merge(crate::web_push::router());
    auth.catalog
        .merge(merge_secret_chats(router, auth))
        .route_layer(middleware::from_fn_with_state(
            auth.clone(),
            require_sign_in,
        ))
        .layer(DefaultBodyLimit::max(MESSAGE_BODY_BYTES))
}

async fn require_sign_in(
    State(auth): State<HostedAuth>,
    request: Request,
    next: Next,
) -> Result<Response, ApiError> {
    match authenticate_session(&auth, request.headers()).await {
        Ok(_) => Ok(next.run(request).await),
        Err(refusal) => {
            let _ = timeout(UNREAD_BODY, skip(request.into_body())).await;
            Err(refusal)
        }
    }
}

async fn skip(body: Body) {
    let mut left = MESSAGE_BODY_BYTES;
    let mut pieces = body.into_data_stream();
    while let Some(Ok(piece)) = pieces.next().await
        && piece.len() < left
    {
        left -= piece.len();
    }
}

#[cfg(target_os = "linux")]
fn merge_secret_chats(router: Router<HostedAuth>, auth: &HostedAuth) -> Router<HostedAuth> {
    if auth.secret_chats.is_some() {
        router.merge(crate::secret_chats::router())
    } else {
        router
    }
}

#[cfg(not(target_os = "linux"))]
fn merge_secret_chats(router: Router<HostedAuth>, _: &HostedAuth) -> Router<HostedAuth> {
    router
}

pub(crate) async fn authenticated_email(
    auth: &HostedAuth,
    headers: &HeaderMap,
) -> Result<String, ApiError> {
    Ok(authenticate_session(auth, headers).await?.subject)
}

pub(super) async fn authorize_hosted(
    State(auth): State<HostedAuth>,
    request: Request,
    next: Next,
) -> Result<Response, ApiError> {
    validate_transport_boundary(&auth, request.headers())?;
    let mut response = next.run(request).await;
    response
        .headers_mut()
        .insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok(response)
}

async fn request_otp(
    State(auth): State<HostedAuth>,
    ConnectInfo(address): ConnectInfo<SocketAddr>,
    body: Result<Json<OtpRequestBody>, JsonRejection>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let body = json_body(body)?;
    let mut state = auth.state.lock().await;
    let now = Instant::now();
    state.cleanup_challenges(now);
    if !state.allow_code_request_from(address.ip(), now) {
        return Ok(accepted());
    }
    let Some(email) = normalize_email(&body.email) else {
        return Ok(accepted());
    };
    if !auth.allowlist.contains(&email) || !state.allow_code_request_for(&email, now) {
        return Ok(accepted());
    }
    let Some(code) = generate_otp() else {
        return Ok(accepted());
    };
    let Ok(digest) = token::otp_digest(&auth.otp_key, &email, &code) else {
        return Ok(accepted());
    };
    let delivery = OtpDelivery {
        email: email.clone(),
        code,
    };
    if auth.queue.try_send(delivery).is_ok() {
        state.insert_challenge(email, digest, now);
    }
    Ok(accepted())
}

async fn verify_otp(
    State(auth): State<HostedAuth>,
    ConnectInfo(address): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    body: Result<Json<OtpVerifyBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    let body = json_body(body)?;
    let mut state = auth.state.lock().await;
    let now = Instant::now();
    if !state.allow_verification_from(address.ip(), now) {
        return Err(unauthorized());
    }
    let Some(email) = normalize_email(&body.email) else {
        return Err(unauthorized());
    };
    let inspection = state.inspect_challenge(&email, now);
    let ChallengeInspection::Open { digest } = inspection else {
        return Err(unauthorized());
    };
    let valid_syntax = body.code.len() == 6 && body.code.bytes().all(|byte| byte.is_ascii_digit());
    if !valid_syntax || !token::otp_matches(&auth.otp_key, &email, &body.code, &digest) {
        return Err(unauthorized());
    }
    let (session_token, record) =
        token::sign_session(&auth.signing_key, &email).map_err(|_| unauthorized())?;
    let cookie = session_cookie(&session_token)
        .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, RESPONSE_ENCODING_FAILED))?;
    if !state.insert_session(record, jsonwebtoken::get_current_timestamp()) {
        return Err(unauthorized());
    }
    state.complete_challenge(&email);
    let native = headers
        .get("x-acpc-client")
        .and_then(|value| value.to_str().ok())
        == Some("native")
        && !headers.contains_key(ORIGIN);
    let body = if native {
        json!({"email":email,"token":session_token})
    } else {
        json!({"email":email})
    };
    let mut response = (StatusCode::OK, Json(body)).into_response();
    response.headers_mut().insert(SET_COOKIE, cookie);
    Ok(response)
}

async fn session(
    State(auth): State<HostedAuth>,
    headers: HeaderMap,
) -> Result<Json<Value>, ApiError> {
    let identity = authenticate_session(&auth, &headers).await?;
    Ok(Json(json!({"email":identity.subject})))
}

async fn logout(State(auth): State<HostedAuth>, headers: HeaderMap) -> Response {
    if let Ok(identity) = authenticate_session(&auth, &headers).await {
        auth.state.lock().await.revoke_session(identity.jti);
    }
    let mut response = Response::new(Body::empty());
    *response.status_mut() = StatusCode::NO_CONTENT;
    response
        .headers_mut()
        .insert(SET_COOKIE, HeaderValue::from_static(CLEAR_COOKIE));
    response
}

pub(crate) async fn authenticate_session(
    auth: &HostedAuth,
    headers: &HeaderMap,
) -> Result<super::state::SessionRecord, ApiError> {
    let credential = credential_token(headers)?;
    let record =
        token::decode_session(&auth.signing_key, &credential).map_err(|_| unauthorized())?;
    let now = jsonwebtoken::get_current_timestamp();
    let valid = auth.state.lock().await.validate_session(&record, now);
    if !valid {
        return Err(unauthorized());
    }
    Ok(record)
}

fn credential_token(headers: &HeaderMap) -> Result<String, ApiError> {
    let authorization: Vec<_> = headers.get_all(AUTHORIZATION).iter().collect();
    if !authorization.is_empty() {
        let [header] = authorization.as_slice() else {
            return Err(unauthorized());
        };
        let value = header.to_str().map_err(|_| unauthorized())?;
        let Some(token) = value.strip_prefix("Bearer ") else {
            return Err(unauthorized());
        };
        if token.is_empty() {
            return Err(unauthorized());
        }
        return bounded_credential(token.to_owned());
    }
    let mut token = None;
    for header in headers.get_all(COOKIE) {
        let header = header.to_str().map_err(|_| unauthorized())?;
        for part in header.split(';') {
            let part = part.trim();
            let Some((name, value)) = part.split_once('=') else {
                continue;
            };
            if name != COOKIE_NAME {
                continue;
            }
            if token.is_some() || value.is_empty() {
                return Err(unauthorized());
            }
            token = Some(value.to_owned());
        }
    }
    let Some(token) = token else {
        return Err(unauthorized());
    };
    bounded_credential(token)
}

fn bounded_credential(token: String) -> Result<String, ApiError> {
    if token.len() <= 4096 {
        Ok(token)
    } else {
        Err(unauthorized())
    }
}

fn validate_transport_boundary(auth: &HostedAuth, headers: &HeaderMap) -> Result<(), ApiError> {
    let host_values: Vec<_> = headers.get_all(HOST).iter().collect();
    let [host_value] = host_values.as_slice() else {
        return Err(ApiError(StatusCode::BAD_REQUEST, INVALID_HOST));
    };
    let host = host_value
        .to_str()
        .map_err(|_| ApiError(StatusCode::BAD_REQUEST, INVALID_HOST))?;
    if host != auth.authority.as_ref() {
        return Err(ApiError(StatusCode::BAD_REQUEST, INVALID_HOST));
    }
    let origins: Vec<_> = headers.get_all(ORIGIN).iter().collect();
    if origins.len() > 1 {
        return Err(ApiError(StatusCode::FORBIDDEN, INVALID_ORIGIN));
    }
    if let Some(origin) = origins.first() {
        let origin = origin
            .to_str()
            .map_err(|_| ApiError(StatusCode::FORBIDDEN, INVALID_ORIGIN))?;
        if origin != auth.public_origin.as_ref() {
            return Err(ApiError(StatusCode::FORBIDDEN, INVALID_ORIGIN));
        }
    }
    Ok(())
}

fn accepted() -> (StatusCode, Json<Value>) {
    (StatusCode::ACCEPTED, Json(json!({"status":"accepted"})))
}

fn unauthorized() -> ApiError {
    ApiError(StatusCode::UNAUTHORIZED, UNAUTHORIZED)
}

fn session_cookie(token: &str) -> Result<HeaderValue, axum::http::header::InvalidHeaderValue> {
    HeaderValue::from_str(&format!(
        "{COOKIE_NAME}={token}; Path=/; Secure; HttpOnly; SameSite=Lax; Max-Age={}",
        token::SESSION_LIFETIME_SECONDS
    ))
}

fn generate_otp() -> Option<String> {
    let zone = u32::MAX - u32::MAX % 1_000_000;
    loop {
        let mut bytes = [0_u8; 4];
        getrandom::fill(&mut bytes).ok()?;
        let value = u32::from_be_bytes(bytes);
        if value < zone {
            return Some(format!("{:06}", value % 1_000_000));
        }
    }
}
