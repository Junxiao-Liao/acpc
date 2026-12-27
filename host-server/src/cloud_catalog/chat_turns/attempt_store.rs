use acpc_protocol::orchestration::ResearchRequest;
use axum::http::StatusCode;
use sha2::Digest;
use uuid::Uuid;

use crate::ApiError;
use crate::cloud_catalog::chat_turns::preview::{AttemptState, WAITING};
use crate::cloud_catalog::orm;
use crate::cloud_catalog::store::{CloudCatalog, now_ms, unavailable};
use crate::cloud_catalog::strings::HOSTED_CHAT_ATTEMPT_ALREADY_RUNNING;
use crate::cloud_catalog::turn::TurnRequest;

pub(crate) struct AttemptRow {
    pub payload_hash: String,
    request_id: String,
    status: String,
    turn_id: Option<String>,
    head: Option<i64>,
    text: Option<String>,
    error: Option<String>,
    research: Option<String>,
}

impl From<orm::ChatPromptAttemptRow> for AttemptRow {
    fn from(row: orm::ChatPromptAttemptRow) -> Self {
        Self {
            payload_hash: row.payload_hash,
            request_id: row.request_id,
            status: row.status,
            turn_id: row.turn_id,
            head: row.head,
            text: row.text,
            error: row.error,
            research: row.research,
        }
    }
}

impl From<AttemptRow> for AttemptState {
    fn from(row: AttemptRow) -> Self {
        let status = match row.status.as_str() {
            "saved" => "saved",
            "failed" => "failed",
            "cancelled" => "cancelled",
            WAITING => WAITING,
            _ => "unknown",
        };
        Self {
            status,
            request_id: Uuid::parse_str(&row.request_id).ok(),
            turn_id: row.turn_id.and_then(|id| Uuid::parse_str(&id).ok()),
            head: row.head,
            error: row.error.map(|error| crate::localized_text(&error)),
            prompt: row.text.filter(|_| matches!(status, "failed" | WAITING)),
            research: research_in(row.research.as_deref()),
            waiting_behind: None,
        }
    }
}

pub(crate) async fn load_attempt(
    catalog: &CloudCatalog,
    owner: &str,
    chat: Uuid,
    request_id: Uuid,
) -> Result<Option<AttemptRow>, ApiError> {
    let fields = orm::ChatPromptAttemptRow::fields();
    let row = orm::ChatPromptAttemptRow::filter(
        fields
            .owner()
            .eq(owner.to_owned())
            .and(fields.chat_id().eq(chat.to_string()))
            .and(fields.request_id().eq(request_id.to_string())),
    )
    .first()
    .exec(&mut catalog.db())
    .await
    .map_err(|_| unavailable())?;
    Ok(row.map(AttemptRow::from))
}

pub(crate) async fn latest_attempt(
    catalog: &CloudCatalog,
    owner: &str,
    chat: Uuid,
) -> Result<Option<AttemptRow>, ApiError> {
    let fields = orm::ChatPromptAttemptRow::fields();
    let row = orm::ChatPromptAttemptRow::filter(
        fields
            .owner()
            .eq(owner.to_owned())
            .and(fields.chat_id().eq(chat.to_string())),
    )
    .order_by((fields.updated_at_ms().desc(), fields.request_id().desc()))
    .first()
    .exec(&mut catalog.db())
    .await
    .map_err(|_| unavailable())?;
    Ok(row.map(AttemptRow::from))
}

pub(crate) async fn fail_starting_attempts(
    catalog: &CloudCatalog,
    error: &str,
) -> anyhow::Result<()> {
    toasty::sql::statement(
        "UPDATE chat_prompt_attempts SET status = 'failed', error = ?1, updated_at_ms = ?2 WHERE status = 'starting'",
    )
    .bind(error.to_owned())
    .bind(now_ms())
    .exec(&mut catalog.db())
    .await?;
    Ok(())
}

pub(crate) async fn insert_attempt(request: &TurnRequest) -> Result<(), ApiError> {
    let now = now_ms();
    orm::ChatPromptAttemptRow::create()
        .owner(request.owner.clone())
        .chat_id(request.chat.to_string())
        .request_id(request.request_id.to_string())
        .payload_hash(fingerprint(request))
        .status(WAITING.to_owned())
        .turn_id(Some(request.turn_id.to_string()))
        .head(Some(request.after_seq))
        .text(Some(request.text.clone()))
        .error(None::<String>)
        .research(
            request
                .research
                .as_ref()
                .and_then(|research| serde_json::to_string(research).ok()),
        )
        .created_at_ms(now)
        .updated_at_ms(now)
        .exec(&mut request.catalog.db())
        .await
        .map_err(|_| ApiError(StatusCode::CONFLICT, HOSTED_CHAT_ATTEMPT_ALREADY_RUNNING))?;
    Ok(())
}

pub(crate) async fn waiting_attempts(
    catalog: &CloudCatalog,
) -> anyhow::Result<Vec<orm::ChatPromptAttemptRow>> {
    let fields = orm::ChatPromptAttemptRow::fields();
    Ok(
        orm::ChatPromptAttemptRow::filter(fields.status().eq(WAITING.to_owned()))
            .order_by((fields.created_at_ms().asc(), fields.request_id().asc()))
            .exec(&mut catalog.db())
            .await?,
    )
}

pub(crate) async fn mark_starting(request: &TurnRequest) -> Result<(), ApiError> {
    toasty::sql::statement(
        "UPDATE chat_prompt_attempts SET status = 'starting', updated_at_ms = ?4 WHERE owner = ?1 AND chat_id = ?2 AND request_id = ?3 AND status = 'waiting'",
    )
    .bind(request.owner.clone())
    .bind(request.chat.to_string())
    .bind(request.request_id.to_string())
    .bind(now_ms())
    .exec(&mut request.catalog.db())
    .await
    .map_err(|_| unavailable())?;
    Ok(())
}

pub(crate) async fn mark_failed(request: &TurnRequest, error: &str) -> Result<(), ApiError> {
    toasty::sql::statement(
        "UPDATE chat_prompt_attempts SET status = 'failed', error = ?4, updated_at_ms = ?5 WHERE owner = ?1 AND chat_id = ?2 AND request_id = ?3 AND status = 'starting'",
    )
    .bind(request.owner.clone())
    .bind(request.chat.to_string())
    .bind(request.request_id.to_string())
    .bind(error.to_owned())
    .bind(now_ms())
    .exec(&mut request.catalog.db())
    .await
    .map_err(|_| unavailable())?;
    Ok(())
}

pub(crate) fn research_in(stored: Option<&str>) -> Option<ResearchRequest> {
    serde_json::from_str(stored?).ok()
}

pub(crate) fn fingerprint(request: &TurnRequest) -> String {
    let mut payload = serde_json::json!({
        "kind": "prompt",
        "text": request.text,
        "after_seq": request.after_seq,
    });
    if let (Some(research), Some(fields)) = (&request.research, payload.as_object_mut()) {
        fields.insert("research".to_owned(), serde_json::json!(research));
    }
    hex::encode(sha2::Sha256::digest(payload.to_string().as_bytes()))
}
