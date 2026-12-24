#[cfg(target_os = "linux")]
use std::sync::Arc;

#[cfg(target_os = "linux")]
use acpc_protocol::events::Event;
use acpc_protocol::events::SessionEvent;
#[cfg(target_os = "linux")]
use axum::http::StatusCode;
use uuid::Uuid;

#[cfg(target_os = "linux")]
use super::{TurnCommitMeta, immediate_transaction, stale_cursor};
use super::{chat_instructions, int_field, text_field, unavailable};
use crate::ApiError;
#[cfg(target_os = "linux")]
use crate::cloud_catalog::orm;
use crate::cloud_catalog::store::CloudCatalog;
#[cfg(target_os = "linux")]
use crate::cloud_catalog::store::now_ms;
#[cfg(target_os = "linux")]
use crate::cloud_catalog::strings::CHAT_NOT_FOUND;

impl CloudCatalog {
    pub(crate) async fn replay(
        &self,
        owner: &str,
        chat: Uuid,
        after_seq: i64,
    ) -> Result<Vec<SessionEvent>, ApiError> {
        let mut db = self.db();
        let chat_key = chat.to_string();
        chat_instructions(&mut db, owner.to_owned(), chat_key.clone()).await?;
        let rows = toasty::sql::query(
            "SELECT seq, payload FROM chat_events WHERE owner = ?1 AND chat_id = ?2 AND seq > ?3 ORDER BY seq LIMIT 96",
        )
        .bind(owner.to_owned())
        .bind(chat_key)
        .bind(after_seq)
        .exec(&mut db)
        .await
        .map_err(|_| unavailable())?;
        let mut events = Vec::new();
        for row in &rows {
            let payload = text_field(row, 1)?;
            events.push(SessionEvent {
                logical_session_id: chat,
                seq: int_field(row, 0)?,
                event: serde_json::from_str(&payload).map_err(|_| unavailable())?,
            });
        }
        Ok(events)
    }

    #[cfg(target_os = "linux")]
    pub(crate) async fn validate_turn_admission(
        &self,
        owner: &str,
        chat: Uuid,
        expected_seq: i64,
    ) -> Result<(), ApiError> {
        let mut db = self.db();
        let chat_key = chat.to_string();
        let rows = toasty::sql::query(
            "SELECT COALESCE((SELECT MAX(seq) FROM chat_events WHERE owner = c.owner AND chat_id = c.id), 0) FROM chats c WHERE c.owner = ?1 AND c.id = ?2",
        )
        .bind(owner.to_owned())
        .bind(chat_key)
        .exec(&mut db)
        .await
        .map_err(|_| unavailable())?;
        let row = rows
            .first()
            .ok_or(ApiError(StatusCode::NOT_FOUND, CHAT_NOT_FOUND))?;
        let head = int_field(row, 0)?;
        if head != expected_seq {
            return Err(stale_cursor());
        }
        Ok(())
    }

    #[cfg(target_os = "linux")]
    pub(crate) async fn commit_turn(
        self,
        owner: String,
        chat: Uuid,
        expected_seq: i64,
        events: Vec<Event>,
        meta: TurnCommitMeta,
    ) -> Result<Vec<SessionEvent>, ApiError> {
        let _guard = Arc::clone(&self.writer).lock_owned().await;
        let changes = self.changes.clone();
        let owner_changes = owner.clone();
        let mut db = self.db();
        let committed = commit_events(&mut db, owner, chat, expected_seq, events, meta).await?;
        changes.send_replace(());
        self.catalog_changes.notify(&owner_changes);
        Ok(committed)
    }
}

#[cfg(target_os = "linux")]
async fn commit_events(
    db: &mut toasty::Db,
    owner: String,
    chat: Uuid,
    expected_seq: i64,
    events: Vec<Event>,
    meta: TurnCommitMeta,
) -> Result<Vec<SessionEvent>, ApiError> {
    let mut transaction = immediate_transaction(db).await?;
    let chat_key = chat.to_string();
    chat_instructions(&mut transaction, owner.clone(), chat_key.clone()).await?;
    let rows = toasty::sql::query(
        "SELECT COALESCE(MAX(seq), 0) FROM chat_events WHERE owner = ?1 AND chat_id = ?2",
    )
    .bind(owner.clone())
    .bind(chat_key.clone())
    .exec(&mut transaction)
    .await
    .map_err(|_| unavailable())?;
    let current_seq = rows
        .first()
        .map(|row| int_field(row, 0))
        .transpose()?
        .ok_or_else(unavailable)?;
    if current_seq != expected_seq {
        return Err(stale_cursor());
    }
    let committed = write_turn_events(
        &mut transaction,
        &owner,
        &chat_key,
        chat,
        current_seq,
        events,
    )
    .await?;
    let end_seq = committed.last().map_or(current_seq, |event| event.seq);
    write_turn_index(
        &mut transaction,
        &owner,
        &chat_key,
        &meta,
        current_seq,
        &committed,
    )
    .await?;
    write_context_summary(&mut transaction, &owner, &chat_key, &meta).await?;
    finalize_prompt_attempt(
        &mut transaction,
        &owner,
        &chat_key,
        &meta,
        &committed,
        end_seq,
    )
    .await?;
    transaction.commit().await.map_err(|_| unavailable())?;
    Ok(committed)
}

#[cfg(target_os = "linux")]
async fn write_turn_events(
    transaction: &mut toasty::Transaction<'_>,
    owner: &str,
    chat_key: &str,
    chat: Uuid,
    current_seq: i64,
    events: Vec<Event>,
) -> Result<Vec<SessionEvent>, ApiError> {
    let mut committed = Vec::with_capacity(events.len());
    for (offset, event) in (1..).zip(events) {
        let seq = current_seq.checked_add(offset).ok_or_else(unavailable)?;
        let payload = serde_json::to_string(&event).map_err(|_| unavailable())?;
        orm::ChatEventRow::create()
            .owner(owner.to_owned())
            .chat_id(chat_key.to_owned())
            .seq(seq)
            .payload(payload)
            .exec(&mut *transaction)
            .await
            .map_err(|_| unavailable())?;
        committed.push(SessionEvent {
            logical_session_id: chat,
            seq,
            event,
        });
    }
    Ok(committed)
}

#[cfg(target_os = "linux")]
async fn write_turn_index(
    transaction: &mut toasty::Transaction<'_>,
    owner: &str,
    chat_key: &str,
    meta: &TurnCommitMeta,
    current_seq: i64,
    committed: &[SessionEvent],
) -> Result<(), ApiError> {
    let start_seq = committed.first().map_or(current_seq, |event| event.seq);
    let end_seq = committed.last().map_or(current_seq, |event| event.seq);
    let answer_seq = committed
        .iter()
        .rev()
        .find(|event| {
            matches!(&event.event, Event::AgentUpdate { update } if matches!(
                update.get("sessionUpdate").and_then(serde_json::Value::as_str),
                Some("agent_message" | "agent_message_chunk")
            ) && update.pointer("/content/text").is_some())
        })
        .map_or(end_seq, |event| event.seq);
    let rows = toasty::sql::query(
        "SELECT index_hash FROM chat_turn_index_state WHERE owner = ?1 AND chat_id = ?2",
    )
    .bind(owner.to_owned())
    .bind(chat_key.to_owned())
    .exec(&mut *transaction)
    .await
    .map_err(|_| unavailable())?;
    let previous_hash = match rows.first() {
        Some(row) => text_field(row, 0)?,
        None if current_seq == 0 => String::new(),
        None => return Err(unavailable()),
    };
    let index_hash = crate::cloud_catalog::chat_turns::derived::index_row_hash(
        &previous_hash,
        &meta.turn_id.to_string(),
        (start_seq, end_seq, answer_seq),
        Some(&meta.harness),
        Some(&meta.model),
        Some(&meta.native_session_id),
    );
    orm::ChatTurnIndexRow::create()
        .owner(owner.to_owned())
        .chat_id(chat_key.to_owned())
        .turn_id(meta.turn_id.to_string())
        .start_seq(start_seq)
        .end_seq(end_seq)
        .answer_seq(answer_seq)
        .harness(Some(meta.harness.clone()))
        .model(Some(meta.model.clone()))
        .native_session_id(Some(meta.native_session_id.clone()))
        .index_version(2)
        .exec(&mut *transaction)
        .await
        .map_err(|_| unavailable())?;
    orm::ChatTurnIndexStateRow::upsert_by_owner_and_chat_id(owner.to_owned(), chat_key.to_owned())
        .head(end_seq)
        .index_hash(index_hash)
        .index_version(2)
        .exec(&mut *transaction)
        .await
        .map_err(|_| unavailable())?;
    orm::ChatTurnBindingRow::create()
        .owner(owner.to_owned())
        .chat_id(chat_key.to_owned())
        .seq(start_seq)
        .harness(meta.harness.clone())
        .model(meta.model.clone())
        .native_session_id(meta.native_session_id.clone())
        .exec(&mut *transaction)
        .await
        .map_err(|_| unavailable())?;
    Ok(())
}

#[cfg(target_os = "linux")]
async fn write_context_summary(
    transaction: &mut toasty::Transaction<'_>,
    owner: &str,
    chat_key: &str,
    meta: &TurnCommitMeta,
) -> Result<(), ApiError> {
    if let Some(summary) = &meta.summary {
        orm::ChatContextSummaryRow::upsert_by_owner_and_chat_id(
            owner.to_owned(),
            chat_key.to_owned(),
        )
        .covered_seq(summary.covered_seq)
        .harness(meta.harness.clone())
        .model(meta.model.clone())
        .revision_hash(format!(
            "{}:{}",
            summary.content_revision_hash, summary.budget_profile_hash
        ))
        .content_revision_hash(summary.content_revision_hash.clone())
        .budget_profile_hash(summary.budget_profile_hash.clone())
        .budget_context_tokens(i64::try_from(summary.budget_context_tokens).unwrap_or(i64::MAX))
        .budget_reserve_tokens(i64::try_from(summary.budget_reserve_tokens).unwrap_or(i64::MAX))
        .summary_version(orm::SUMMARY_VERSION)
        .summary(summary.summary.clone())
        .updated_at_ms(now_ms())
        .exec(&mut *transaction)
        .await
        .map_err(|_| unavailable())?;
    }
    Ok(())
}

#[cfg(target_os = "linux")]
async fn finalize_prompt_attempt(
    transaction: &mut toasty::Transaction<'_>,
    owner: &str,
    chat_key: &str,
    meta: &TurnCommitMeta,
    committed: &[SessionEvent],
    end_seq: i64,
) -> Result<(), ApiError> {
    if let Some(request_id) = meta.request_id {
        let answer_text = committed.iter().rev().find_map(|event| match &event.event {
            Event::AgentUpdate { update }
                if matches!(
                    update
                        .get("sessionUpdate")
                        .and_then(serde_json::Value::as_str),
                    Some("agent_message" | "agent_message_chunk")
                ) =>
            {
                update
                    .pointer("/content/text")
                    .and_then(serde_json::Value::as_str)
                    .map(str::to_owned)
            }
            _ => None,
        });
        let update = toasty::sql::statement(
            "UPDATE chat_prompt_attempts SET status = 'saved', turn_id = ?4, head = ?6, text = ?7, error = NULL, updated_at_ms = ?5 WHERE owner = ?1 AND chat_id = ?2 AND request_id = ?3 AND status = 'starting'",
        )
        .bind(owner.to_owned())
        .bind(chat_key.to_owned())
        .bind(request_id.to_string())
        .bind(meta.turn_id.to_string())
        .bind(now_ms())
        .bind(end_seq);
        let update = match answer_text {
            Some(text) => update.bind(text),
            None => update.bind_typed(
                toasty::stmt::Value::Null,
                toasty_core::schema::db::Type::Text,
            ),
        };
        let updated = update
            .exec(&mut *transaction)
            .await
            .map_err(|_| unavailable())?;
        if updated != 1 {
            return Err(unavailable());
        }
    }
    Ok(())
}
