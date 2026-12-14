use std::time::{SystemTime, UNIX_EPOCH};

use acpc_protocol::events::SessionEvent;
use axum::http::StatusCode;
use uuid::Uuid;

use crate::ApiError;

pub(super) async fn chat_project_context(
    connection: &turso::Connection,
    owner: String,
    chat: String,
) -> Result<(String, Option<String>), ApiError> {
    let mut rows = connection
        .query(
            "SELECT COALESCE(p.instructions, ''), c.project_id FROM chats c LEFT JOIN chat_projects p ON p.owner = c.owner AND p.id = c.project_id WHERE c.owner = ?1 AND c.id = ?2".to_owned(),
            turso::params![owner, chat],
        )
        .await
        .map_err(|_| super::store::unavailable())?;
    let row = rows
        .next()
        .await
        .map_err(|_| super::store::unavailable())?
        .ok_or(ApiError(StatusCode::NOT_FOUND, "cloud chat not found"))?;
    let instructions: String = row.get(0).map_err(|_| super::store::unavailable())?;
    let project_id = super::store::optional_text(&row, 1)?;
    Ok((instructions, project_id))
}

pub(super) async fn read_events(
    connection: turso::Connection,
    chat: Uuid,
    sql: &'static str,
    params: impl turso::IntoParams + Send + 'static,
) -> Result<Vec<SessionEvent>, ApiError> {
    let mut rows = connection
        .query(sql, params)
        .await
        .map_err(|_| super::store::unavailable())?;
    let mut events = Vec::new();
    while let Some(row) = rows.next().await.map_err(|_| super::store::unavailable())? {
        let payload: String = row.get(1).map_err(|_| super::store::unavailable())?;
        events.push(SessionEvent {
            logical_session_id: chat,
            seq: row.get(0).map_err(|_| super::store::unavailable())?,
            event: serde_json::from_str(&payload).map_err(|_| super::store::unavailable())?,
        });
    }
    Ok(events)
}

pub(super) fn optional_text(row: &turso::Row, index: usize) -> Result<Option<String>, ApiError> {
    match row.get_value(index).map_err(|_| unavailable())? {
        turso::Value::Null => Ok(None),
        turso::Value::Text(value) => Ok(Some(value)),
        _ => Err(unavailable()),
    }
}

pub(crate) fn stale_cursor() -> ApiError {
    ApiError(StatusCode::CONFLICT, "cloud chat cursor changed")
}

pub(super) fn unavailable() -> ApiError {
    ApiError(
        StatusCode::INTERNAL_SERVER_ERROR,
        "cloud catalog unavailable",
    )
}

pub(super) fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0)
}
