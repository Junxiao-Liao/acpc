use axum::extract::{Request, State};
use axum::http::header::{AUTHORIZATION, CACHE_CONTROL, HOST, ORIGIN};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::middleware::Next;
use axum::response::Response;
use subtle::ConstantTimeEq;

use crate::strings::{INVALID_HOST, INVALID_ORIGIN, UNAUTHORIZED};
use crate::{ApiError, HostState};

pub(crate) async fn authorize(
    State(state): State<HostState>,
    request: Request,
    next: Next,
) -> Result<Response, ApiError> {
    validate_host(state.authority.as_ref(), request.headers())?;
    let credentials = request
        .headers()
        .get(AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .ok_or(ApiError(StatusCode::UNAUTHORIZED, UNAUTHORIZED))?;
    let provided = credentials
        .strip_prefix("Bearer ")
        .ok_or(ApiError(StatusCode::UNAUTHORIZED, UNAUTHORIZED))?
        .as_bytes();
    let expected = state.token.as_bytes();
    if provided.len() != expected.len() || !bool::from(provided.ct_eq(expected)) {
        return Err(ApiError(StatusCode::UNAUTHORIZED, UNAUTHORIZED));
    }
    let mut response = next.run(request).await;
    response
        .headers_mut()
        .insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok(response)
}

fn validate_host(authority: &str, headers: &HeaderMap) -> Result<(), ApiError> {
    let host = headers
        .get(HOST)
        .and_then(|value| value.to_str().ok())
        .ok_or(ApiError(StatusCode::BAD_REQUEST, INVALID_HOST))?;
    if host != authority {
        return Err(ApiError(StatusCode::BAD_REQUEST, INVALID_HOST));
    }
    if let Some(origin) = headers.get(ORIGIN) {
        let origin = origin
            .to_str()
            .map_err(|_| ApiError(StatusCode::FORBIDDEN, INVALID_ORIGIN))?;
        if origin.strip_prefix("http://") != Some(authority) {
            return Err(ApiError(StatusCode::FORBIDDEN, INVALID_ORIGIN));
        }
    }
    Ok(())
}
