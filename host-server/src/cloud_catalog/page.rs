use axum::extract::Query;
use axum::extract::rejection::QueryRejection;
use axum::http::StatusCode;
use serde::Deserialize;
use uuid::Uuid;

use super::strings::INVALID_CATALOG_PAGE;
use crate::ApiError;

const MAX_LIMIT: i64 = 100;

#[derive(Deserialize)]
pub(super) struct PageQuery {
    limit: Option<i64>,
    before: Option<String>,
    project_id: Option<Uuid>,
}

pub(super) struct CatalogPage {
    pub(super) created_at_ms: i64,
    pub(super) id: String,
    pub(super) limit: i64,
    pub(super) project_id: Option<Uuid>,
}

pub(super) fn parse(
    query: Result<Query<PageQuery>, QueryRejection>,
) -> Result<CatalogPage, ApiError> {
    let invalid = || ApiError(StatusCode::BAD_REQUEST, INVALID_CATALOG_PAGE);
    let Query(query) = query.map_err(|_| invalid())?;
    let limit = query.limit.unwrap_or(MAX_LIMIT);
    if !(1..=MAX_LIMIT).contains(&limit) {
        return Err(invalid());
    }
    let (created_at_ms, id) = if let Some(before) = query.before {
        let (created, id) = before.split_once(':').ok_or_else(invalid)?;
        let created: i64 = created.parse().map_err(|_| invalid())?;
        if created < 0 {
            return Err(invalid());
        }
        let id = Uuid::parse_str(id).map_err(|_| invalid())?;
        (created, id.to_string())
    } else {
        (i64::MAX, "~".to_owned())
    };
    Ok(CatalogPage {
        created_at_ms,
        id,
        limit,
        project_id: query.project_id,
    })
}
