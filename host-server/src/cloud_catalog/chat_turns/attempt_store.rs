use acpc_protocol::events::SessionEvent;
use axum::http::StatusCode;
use sha2::Digest;
use uuid::Uuid;

use crate::ApiError;
use crate::cloud_catalog::store::CloudCatalog;

pub(crate) struct AttemptRow {
    pub payload_hash: String,
    pub status: String,
    pub turn_id: Option<Uuid>,
    pub head: Option<i64>,
    pub text: Option<String>,
    pub error: Option<String>,
}

pub(crate) async fn load_attempt(
    catalog: &CloudCatalog,
    owner: &str,
    chat: Uuid,
    request_id: Uuid,
) -> Result<Option<AttemptRow>, ApiError> {
    let connection = catalog.connection().await.map_err(|_| unavailable())?;
    let mut rows = connection
        .query(
            "SELECT payload_hash, status, turn_id, head, text, error FROM chat_prompt_attempts WHERE owner = ?1 AND chat_id = ?2 AND request_id = ?3",
            turso::params![owner.to_owned(), chat.to_string(), request_id.to_string()],
        )
        .await
        .map_err(|_| unavailable())?;
    let Some(row) = rows.next().await.map_err(|_| unavailable())? else {
        return Ok(None);
    };
    let turn: Option<String> = crate::cloud_catalog::store::optional_text(&row, 2)?;
    Ok(Some(AttemptRow {
        payload_hash: row.get(0).map_err(|_| unavailable())?,
        status: row.get(1).map_err(|_| unavailable())?,
        turn_id: turn
            .map(|value| Uuid::parse_str(&value).map_err(|_| unavailable()))
            .transpose()?,
        head: row.get(3).map_err(|_| unavailable())?,
        text: crate::cloud_catalog::store::optional_text(&row, 4)?,
        error: crate::cloud_catalog::store::optional_text(&row, 5)?,
    }))
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn insert_attempt(
    catalog: &CloudCatalog,
    owner: &str,
    chat: Uuid,
    request_id: Uuid,
    fingerprint: &str,
    head: i64,
    turn_id: Uuid,
) -> Result<(), ApiError> {
    let connection = catalog.connection().await.map_err(|_| unavailable())?;
    let now = crate::cloud_catalog::store::now_ms();
    connection
        .execute(
            "INSERT INTO chat_prompt_attempts (owner, chat_id, request_id, payload_hash, status, turn_id, head, created_at_ms, updated_at_ms) VALUES (?1, ?2, ?3, ?4, 'starting', ?5, ?6, ?7, ?7)",
            turso::params![
                owner.to_owned(),
                chat.to_string(),
                request_id.to_string(),
                fingerprint.to_owned(),
                turn_id.to_string(),
                head,
                now
            ],
        )
        .await
        .map_err(|_| ApiError(StatusCode::CONFLICT, "hosted chat attempt is already running"))?;
    Ok(())
}

pub(crate) async fn mark_failed(
    catalog: &CloudCatalog,
    owner: &str,
    chat: Uuid,
    request_id: Uuid,
    error: &str,
) -> Result<(), ApiError> {
    let connection = catalog.connection().await.map_err(|_| unavailable())?;
    connection
        .execute(
            "UPDATE chat_prompt_attempts SET status = 'failed', text = NULL, error = ?4, updated_at_ms = ?5 WHERE owner = ?1 AND chat_id = ?2 AND request_id = ?3 AND status != 'saved'",
            turso::params![
                owner.to_owned(),
                chat.to_string(),
                request_id.to_string(),
                error.to_owned(),
                crate::cloud_catalog::store::now_ms()
            ],
        )
        .await
        .map_err(|_| unavailable())?;
    Ok(())
}

pub(crate) async fn committed_turn_events(
    catalog: &CloudCatalog,
    owner: &str,
    chat: Uuid,
    turn_id: Uuid,
) -> Result<Vec<SessionEvent>, ApiError> {
    let connection = catalog.connection().await.map_err(|_| unavailable())?;
    let mut rows = connection
        .query(
            "SELECT start_seq, end_seq FROM chat_turn_index WHERE owner = ?1 AND chat_id = ?2 AND turn_id = ?3",
            turso::params![owner.to_owned(), chat.to_string(), turn_id.to_string()],
        )
        .await
        .map_err(|_| unavailable())?;
    let row = rows
        .next()
        .await
        .map_err(|_| unavailable())?
        .ok_or_else(unavailable)?;
    let start: i64 = row.get(0).map_err(|_| unavailable())?;
    let end: i64 = row.get(1).map_err(|_| unavailable())?;
    drop(rows);
    let mut rows = connection
        .query(
            "SELECT seq, payload FROM chat_events WHERE owner = ?1 AND chat_id = ?2 AND seq >= ?3 AND seq <= ?4 ORDER BY seq",
            turso::params![owner.to_owned(), chat.to_string(), start, end],
        )
        .await
        .map_err(|_| unavailable())?;
    let mut events = Vec::new();
    while let Some(row) = rows.next().await.map_err(|_| unavailable())? {
        let payload: String = row.get(1).map_err(|_| unavailable())?;
        events.push(SessionEvent {
            logical_session_id: chat,
            seq: row.get(0).map_err(|_| unavailable())?,
            event: serde_json::from_str(&payload).map_err(|_| unavailable())?,
        });
    }
    if events.len() != usize::try_from(end - start + 1).unwrap_or(0) {
        return Err(unavailable());
    }
    Ok(events)
}

pub(crate) fn fingerprint(text: &str, after_seq: i64) -> String {
    let payload = serde_json::to_string(&serde_json::json!({
        "kind": "prompt",
        "text": text,
        "after_seq": after_seq,
    }))
    .unwrap_or_default();
    hex::encode(sha2::Sha256::digest(payload.as_bytes()))
}

fn unavailable() -> ApiError {
    crate::cloud_catalog::store::unavailable()
}
