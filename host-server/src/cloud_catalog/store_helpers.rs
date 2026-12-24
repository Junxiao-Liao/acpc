use std::time::{SystemTime, UNIX_EPOCH};

use axum::http::StatusCode;

use super::strings::{CATALOG_UNAVAILABLE, CHAT_CURSOR_CHANGED, CHAT_NOT_FOUND};
use crate::ApiError;

pub(super) async fn chat_project_context(
    executor: &mut dyn toasty::Executor,
    owner: String,
    chat: String,
) -> Result<(String, Option<String>), ApiError> {
    let rows = toasty::sql::query(
        "SELECT COALESCE(p.instructions, ''), c.project_id FROM chats c LEFT JOIN chat_projects p ON p.owner = c.owner AND p.id = c.project_id WHERE c.owner = ?1 AND c.id = ?2",
    )
    .bind(owner)
    .bind(chat)
    .exec(executor)
    .await
    .map_err(|_| super::store::unavailable())?;
    let row = rows
        .first()
        .ok_or(ApiError(StatusCode::NOT_FOUND, CHAT_NOT_FOUND))?;
    let instructions = super::store::text_field(row, 0)?;
    let project_id = super::store::optional_text(row, 1)?;
    Ok((instructions, project_id))
}

pub(crate) fn stale_cursor() -> ApiError {
    ApiError(StatusCode::CONFLICT, CHAT_CURSOR_CHANGED)
}

pub(super) fn unavailable() -> ApiError {
    ApiError(StatusCode::INTERNAL_SERVER_ERROR, CATALOG_UNAVAILABLE)
}

pub(super) fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0)
}

pub(super) fn truncate_utf8_preview(text: &str) -> String {
    const PREVIEW_LIMIT: usize = 64 * 1024;
    if text.len() <= PREVIEW_LIMIT {
        return text.to_owned();
    }
    let mut end = PREVIEW_LIMIT;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].to_owned()
}
