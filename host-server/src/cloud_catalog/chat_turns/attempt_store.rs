use acpc_protocol::events::SessionEvent;
use axum::http::StatusCode;
use sha2::Digest;
use uuid::Uuid;

use crate::ApiError;
use crate::cloud_catalog::orm;
use crate::cloud_catalog::store::CloudCatalog;
use crate::cloud_catalog::strings::HOSTED_CHAT_ATTEMPT_ALREADY_RUNNING;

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
    let mut db = catalog.db();
    let row = orm::ChatPromptAttemptRow::filter(
        orm::ChatPromptAttemptRow::fields()
            .owner()
            .eq(owner.to_owned())
            .and(
                orm::ChatPromptAttemptRow::fields()
                    .chat_id()
                    .eq(chat.to_string()),
            )
            .and(
                orm::ChatPromptAttemptRow::fields()
                    .request_id()
                    .eq(request_id.to_string()),
            ),
    )
    .first()
    .exec(&mut db)
    .await
    .map_err(|_| unavailable())?;
    let Some(row) = row else {
        return Ok(None);
    };
    Ok(Some(AttemptRow {
        payload_hash: row.payload_hash,
        status: row.status,
        turn_id: row
            .turn_id
            .map(|value| Uuid::parse_str(&value).map_err(|_| unavailable()))
            .transpose()?,
        head: row.head,
        text: row.text,
        error: row.error,
    }))
}

pub(crate) async fn fail_starting_attempts(
    catalog: &CloudCatalog,
    error: &str,
) -> anyhow::Result<()> {
    let mut db = catalog.db();
    toasty::sql::statement(
        "UPDATE chat_prompt_attempts SET status = 'failed', text = NULL, error = ?1, updated_at_ms = ?2 WHERE status = 'starting'",
    )
    .bind(error.to_owned())
    .bind(crate::cloud_catalog::store::now_ms())
    .exec(&mut db)
    .await?;
    Ok(())
}

pub(crate) struct AttemptInsertion {
    pub request_id: Uuid,
    pub fingerprint: String,
    pub head: i64,
    pub turn_id: Uuid,
}

pub(crate) async fn insert_attempt(
    catalog: &CloudCatalog,
    owner: &str,
    chat: Uuid,
    insertion: AttemptInsertion,
) -> Result<(), ApiError> {
    let mut db = catalog.db();
    let now = crate::cloud_catalog::store::now_ms();
    orm::ChatPromptAttemptRow::create()
        .owner(owner.to_owned())
        .chat_id(chat.to_string())
        .request_id(insertion.request_id.to_string())
        .payload_hash(insertion.fingerprint.clone())
        .status("starting".to_owned())
        .turn_id(Some(insertion.turn_id.to_string()))
        .head(Some(insertion.head))
        .text(None::<String>)
        .error(None::<String>)
        .created_at_ms(now)
        .updated_at_ms(now)
        .exec(&mut db)
        .await
        .map_err(|_| ApiError(StatusCode::CONFLICT, HOSTED_CHAT_ATTEMPT_ALREADY_RUNNING))?;
    Ok(())
}

pub(crate) async fn mark_failed(
    catalog: &CloudCatalog,
    owner: &str,
    chat: Uuid,
    request_id: Uuid,
    error: &str,
) -> Result<(), ApiError> {
    let mut db = catalog.db();
    toasty::sql::statement(
        "UPDATE chat_prompt_attempts SET status = 'failed', text = NULL, error = ?4, updated_at_ms = ?5 WHERE owner = ?1 AND chat_id = ?2 AND request_id = ?3 AND status != 'saved'",
    )
    .bind(owner.to_owned())
    .bind(chat.to_string())
    .bind(request_id.to_string())
    .bind(error.to_owned())
    .bind(crate::cloud_catalog::store::now_ms())
    .exec(&mut db)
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
    let mut db = catalog.db();
    let index_row = orm::ChatTurnIndexRow::filter(
        orm::ChatTurnIndexRow::fields()
            .owner()
            .eq(owner.to_owned())
            .and(
                orm::ChatTurnIndexRow::fields()
                    .chat_id()
                    .eq(chat.to_string()),
            )
            .and(
                orm::ChatTurnIndexRow::fields()
                    .turn_id()
                    .eq(turn_id.to_string()),
            ),
    )
    .first()
    .exec(&mut db)
    .await
    .map_err(|_| unavailable())?
    .ok_or_else(unavailable)?;
    let start = index_row.start_seq;
    let end = index_row.end_seq;
    let rows = orm::ChatEventRow::filter(
        orm::ChatEventRow::fields()
            .owner()
            .eq(owner.to_owned())
            .and(orm::ChatEventRow::fields().chat_id().eq(chat.to_string()))
            .and(orm::ChatEventRow::fields().seq().ge(start))
            .and(orm::ChatEventRow::fields().seq().le(end)),
    )
    .order_by(orm::ChatEventRow::fields().seq().asc())
    .exec(&mut db)
    .await
    .map_err(|_| unavailable())?;
    let mut events = Vec::new();
    for row in rows {
        events.push(SessionEvent {
            logical_session_id: chat,
            seq: row.seq,
            event: serde_json::from_str(&row.payload).map_err(|_| unavailable())?,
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
