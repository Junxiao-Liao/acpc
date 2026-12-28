use axum::extract::rejection::QueryRejection;
use axum::extract::{Json, Query, State};
use axum::http::StatusCode;
use serde::Deserialize;

use crate::ApiError;
use crate::cloud_catalog::server_records::log_entries::LogEntry;
use crate::hosted_auth::HostedAuth;
use crate::strings::INVALID_HISTORY_CURSOR;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Part {
    before: Option<i64>,
    #[serde(default)]
    problems: bool,
}

pub(super) async fn show(
    State(auth): State<HostedAuth>,
    part: Result<Query<Part>, QueryRejection>,
) -> Result<Json<Vec<LogEntry>>, ApiError> {
    let Query(part) =
        part.map_err(|_| ApiError(StatusCode::BAD_REQUEST, INVALID_HISTORY_CURSOR))?;
    let before = part.before.unwrap_or(i64::MAX);
    let records = auth.catalog.server_records()?;
    Ok(Json(records.log_entries(before, part.problems).await?))
}
