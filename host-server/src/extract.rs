use axum::Json;
use axum::extract::rejection::{JsonRejection, PathRejection, QueryRejection};
use axum::extract::{Path, Query};
use axum::http::StatusCode;

use crate::ApiError;
use crate::strings::{
    EVENT_REPLAY_FAILED, INVALID_REPLAY_CURSOR, INVALID_REQUEST_BODY, INVALID_SESSION_PATH,
};

pub(crate) fn path_value<T>(path: Result<Path<T>, PathRejection>) -> Result<T, ApiError> {
    path.map(|Path(path)| path)
        .map_err(|_| ApiError(StatusCode::BAD_REQUEST, INVALID_SESSION_PATH))
}

pub(crate) fn query_value<T>(query: Result<Query<T>, QueryRejection>) -> Result<T, ApiError> {
    query
        .map(|Query(query)| query)
        .map_err(|_| ApiError(StatusCode::BAD_REQUEST, INVALID_REPLAY_CURSOR))
}

pub(crate) fn json_body<T>(body: Result<Json<T>, JsonRejection>) -> Result<T, ApiError> {
    body.map(|Json(body)| body)
        .map_err(|_| ApiError(StatusCode::BAD_REQUEST, INVALID_REQUEST_BODY))
}

pub(crate) fn replay_error(_error: anyhow::Error) -> ApiError {
    ApiError(StatusCode::INTERNAL_SERVER_ERROR, EVENT_REPLAY_FAILED)
}
