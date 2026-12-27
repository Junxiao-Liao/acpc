use std::net::SocketAddr;
use std::time::Duration;

use axum::extract::rejection::JsonRejection;
use axum::extract::{ConnectInfo, DefaultBodyLimit, Json, State};
use axum::http::header::{
    AUTHORIZATION, CACHE_CONTROL, COOKIE, HOST, ORIGIN, RETRY_AFTER, SET_COOKIE,
};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::{Router, body::Body, extract::Request};
use futures_util::StreamExt;
use rust_i18n::t;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::time::{Instant, timeout};

use super::HostedAuth;
use super::config::normalize_email;
use super::delivery::OtpDelivery;
use super::mail_allowance::TIME_BETWEEN_MAILS;
use super::sign_ins::LeftSignIns;
use super::state::{AuthState, SessionRecord};
use super::strings::{RESPONSE_ENCODING_FAILED, TOO_MANY_TRIES};
use super::token;
use super::visitor::visitor_address;
use crate::extract::json_body;
use crate::mutation::commit;
use crate::strings::{INVALID_HOST, INVALID_ORIGIN, UNAUTHORIZED};
use crate::web_app::WebApp;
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

enum SignInRefusal {
    Api(ApiError),
    TryAgainIn(Duration),
}

impl From<ApiError> for SignInRefusal {
    fn from(error: ApiError) -> Self {
        Self::Api(error)
    }
}

impl IntoResponse for SignInRefusal {
    fn into_response(self) -> Response {
        match self {
            Self::Api(error) => error.into_response(),
            Self::TryAgainIn(wait) => {
                let seconds = whole_seconds(wait);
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

const SIGN_IN_BODY_BYTES: usize = 64 * 1024;

pub(crate) fn router(auth: HostedAuth, web_app: Option<WebApp>) -> Router {
    let api = api_routes(auth.clone()).merge(crate::health::router());
    match web_app {
        Some(web_app) => api.merge(
            web_app
                .router()
                .layer(middleware::from_fn_with_state(auth, require_public_address)),
        ),
        None => api,
    }
}

fn api_routes(auth: HostedAuth) -> Router {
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
    let router = merge_administration(router, auth);
    auth.catalog
        .merge(merge_secret_chats(router, auth))
        .route_layer(middleware::from_fn_with_state(
            auth.clone(),
            require_sign_in,
        ))
        .layer(DefaultBodyLimit::max(MESSAGE_BODY_BYTES))
}

#[cfg(feature = "cloud-catalog")]
fn merge_administration(router: Router<HostedAuth>, auth: &HostedAuth) -> Router<HostedAuth> {
    router.merge(crate::administration::router(auth))
}

#[cfg(not(feature = "cloud-catalog"))]
fn merge_administration(router: Router<HostedAuth>, _: &HostedAuth) -> Router<HostedAuth> {
    router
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

async fn require_public_address(
    State(auth): State<HostedAuth>,
    request: Request,
    next: Next,
) -> Result<Response, ApiError> {
    validate_transport_boundary(&auth, request.headers())?;
    Ok(next.run(request).await)
}

async fn request_otp(
    State(auth): State<HostedAuth>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    body: Result<Json<OtpRequestBody>, JsonRejection>,
) -> Result<(StatusCode, Json<Value>), SignInRefusal> {
    let body = json_body(body)?;
    let mut state = auth.state.lock().await;
    let now = Instant::now();
    state
        .admit_code_request(visitor_address(peer, &headers), now)
        .map_err(SignInRefusal::TryAgainIn)?;
    let Some(email) = normalize_email(&body.email) else {
        return Ok(accepted(TIME_BETWEEN_MAILS));
    };
    let mail = state.take_mail(&email, now);
    if mail.granted && auth.people.may_sign_in(&email) {
        send_code(&auth, &mut state, email, now);
    }
    Ok(accepted(mail.next_in))
}

fn send_code(auth: &HostedAuth, state: &mut AuthState, email: String, now: Instant) {
    let Some(code) = generate_otp() else {
        return;
    };
    let Ok(digest) = token::otp_digest(&auth.otp_key, &email, &code) else {
        return;
    };
    let delivery = OtpDelivery {
        email: email.clone(),
        code,
        handed_over_at: now,
    };
    match auth.mails.add(delivery) {
        Ok(()) => state.add_code(email, digest, now),
        Err(unsent) => state.give_mail_back(&unsent.email, unsent.handed_over_at),
    }
}

async fn verify_otp(
    State(auth): State<HostedAuth>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    body: Result<Json<OtpVerifyBody>, JsonRejection>,
) -> Result<Response, SignInRefusal> {
    let body = json_body(body)?;
    let mut state = auth.state.lock().await;
    let now = Instant::now();
    state
        .admit_verification(visitor_address(peer, &headers), now)
        .map_err(SignInRefusal::TryAgainIn)?;
    let Some(email) = normalize_email(&body.email) else {
        return Err(unauthorized().into());
    };
    let redeemed = state.redeem_code(&email, now, |digest| {
        token::otp_matches(&auth.otp_key, &email, &body.code, digest)
    });
    if !redeemed || !auth.people.may_sign_in(&email) {
        return Err(unauthorized().into());
    }
    let session_token =
        token::sign_session(&auth.signing_key, &email).map_err(|_| unauthorized())?;
    let cookie = session_cookie(&session_token)
        .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, RESPONSE_ENCODING_FAILED))?;
    let native = headers
        .get("x-acpc-client")
        .and_then(|value| value.to_str().ok())
        == Some("native")
        && !headers.contains_key(ORIGIN);
    let body = if native {
        json!({"email":email,"token":session_token})
    } else {
        identity(&auth, &email)
    };
    let mut response = (StatusCode::OK, Json(body)).into_response();
    response.headers_mut().insert(SET_COOKIE, cookie);
    Ok(response)
}

fn identity(auth: &HostedAuth, email: &str) -> Value {
    if auth.people.is_admin(email) {
        json!({"email":email,"admin":true})
    } else {
        json!({"email":email})
    }
}

async fn session(
    State(auth): State<HostedAuth>,
    headers: HeaderMap,
) -> Result<Json<Value>, ApiError> {
    let identity = authenticate_session(&auth, &headers).await?;
    Ok(Json(self::identity(&auth, &identity.subject)))
}

async fn end_sign_in(auth: HostedAuth, identity: SessionRecord) -> Result<(), ApiError> {
    let now = jsonwebtoken::get_current_timestamp();
    auth.catalog
        .remember_ended_sign_in(identity.jti, identity.expires_at, now)
        .await?;
    let left = auth.state.lock().await.end_session(&identity);
    if left == LeftSignIns::None {
        auth.end_secret_chats_of(identity.subject);
    }
    Ok(())
}

async fn logout(State(auth): State<HostedAuth>, headers: HeaderMap) -> Result<Response, ApiError> {
    if let Ok(identity) = authenticate_session(&auth, &headers).await {
        commit(end_sign_in(auth, identity)).await?;
    }
    let mut response = Response::new(Body::empty());
    *response.status_mut() = StatusCode::NO_CONTENT;
    response
        .headers_mut()
        .insert(SET_COOKIE, HeaderValue::from_static(CLEAR_COOKIE));
    Ok(response)
}

pub(crate) async fn authenticate_session(
    auth: &HostedAuth,
    headers: &HeaderMap,
) -> Result<SessionRecord, ApiError> {
    let credential = credential_token(headers)?;
    let record =
        token::decode_session(&auth.signing_key, &credential).map_err(|_| unauthorized())?;
    if !auth.people.accept(&record) || !auth.state.lock().await.recognise(&record) {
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

fn accepted(next_mail_in: Duration) -> (StatusCode, Json<Value>) {
    let body = json!({
        "status":"accepted",
        "resend_after_seconds":whole_seconds(next_mail_in),
    });
    (StatusCode::ACCEPTED, Json(body))
}

fn whole_seconds(duration: Duration) -> u64 {
    duration.as_millis().div_ceil(1000) as u64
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
