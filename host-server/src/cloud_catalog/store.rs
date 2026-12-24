#[cfg(target_os = "linux")]
use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;

use acpc_protocol::events::{Event, SessionEvent};
use axum::http::StatusCode;
use tokio::sync::{Mutex, watch};
use uuid::Uuid;

mod controls;

use super::changes::CatalogChanges;
use super::orm;
use super::page::CatalogPage;
use super::records::ChatRecord;
use super::strings::{CHAT_CREATION_REQUEST_CONFLICT, CHAT_NOT_FOUND, PROJECT_NOT_FOUND};
use crate::ApiError;

pub(crate) use super::store_helpers::stale_cursor;
pub(super) use super::store_helpers::{now_ms, unavailable};

const CHAT_CHILD_DELETE_STATEMENTS: &[&str] = &[
    "DELETE FROM chat_events WHERE owner = ?1 AND chat_id = ?2",
    "DELETE FROM chat_creation_requests WHERE owner = ?1 AND chat_id = ?2",
    "DELETE FROM chat_control_preferences WHERE owner = ?1 AND chat_id = ?2",
    "DELETE FROM chat_prompt_attempts WHERE owner = ?1 AND chat_id = ?2",
    "DELETE FROM chat_context_summaries WHERE owner = ?1 AND chat_id = ?2",
    "DELETE FROM chat_switch_bindings WHERE owner = ?1 AND chat_id = ?2",
    "DELETE FROM chat_turn_bindings WHERE owner = ?1 AND chat_id = ?2",
    "DELETE FROM chat_turn_index_state WHERE owner = ?1 AND chat_id = ?2",
    "DELETE FROM chat_turn_index WHERE owner = ?1 AND chat_id = ?2",
    "DELETE FROM chat_settings WHERE owner = ?1 AND chat_id = ?2",
];

#[derive(Clone)]
pub(super) struct CloudCatalog {
    db: toasty::Db,
    pub(super) writer: Arc<Mutex<()>>,
    changes: watch::Sender<()>,
    pub(super) catalog_changes: CatalogChanges,
}

pub(super) async fn open(path: &Path) -> anyhow::Result<CloudCatalog> {
    super::path::validate(path)?;
    acpc_core::db::migrate_file(path, &super::schema::MIGRATION_PLAN).await?;
    let db = acpc_core::db::connect_file(path, super::orm::models()).await?;
    Ok(CloudCatalog {
        db,
        writer: Arc::new(Mutex::new(())),
        changes: watch::channel(()).0,
        catalog_changes: CatalogChanges::default(),
    })
}

pub(super) fn int_field(row: &toasty::stmt::Value, index: usize) -> Result<i64, ApiError> {
    acpc_core::db::value_as_i64(field(row, index)?).ok_or_else(unavailable)
}

pub(super) fn text_field(row: &toasty::stmt::Value, index: usize) -> Result<String, ApiError> {
    acpc_core::db::value_as_string(field(row, index)?).ok_or_else(unavailable)
}

pub(super) fn optional_text(
    row: &toasty::stmt::Value,
    index: usize,
) -> Result<Option<String>, ApiError> {
    match field(row, index)? {
        toasty::stmt::Value::Null => Ok(None),
        value => acpc_core::db::value_as_string(value)
            .map(Some)
            .ok_or_else(unavailable),
    }
}

fn field(row: &toasty::stmt::Value, index: usize) -> Result<&toasty::stmt::Value, ApiError> {
    row.as_record()
        .and_then(|record| record.fields.get(index))
        .ok_or_else(unavailable)
}

pub(super) async fn immediate_transaction<'db>(
    db: &'db mut toasty::Db,
) -> Result<toasty::Transaction<'db>, ApiError> {
    db.transaction_builder()
        .mode(toasty_core::driver::operation::TransactionMode::Immediate)
        .begin()
        .await
        .map_err(|_| unavailable())
}

pub(super) async fn deferred_transaction<'db>(
    db: &'db mut toasty::Db,
) -> Result<toasty::Transaction<'db>, ApiError> {
    db.transaction_builder()
        .mode(toasty_core::driver::operation::TransactionMode::Deferred)
        .begin()
        .await
        .map_err(|_| unavailable())
}

#[derive(Clone)]
pub(super) struct TurnCommitMeta {
    pub turn_id: Uuid,
    pub harness: String,
    pub model: String,
    pub native_session_id: String,
    pub request_id: Option<Uuid>,
    pub summary: Option<SummaryCommit>,
}

#[derive(Clone)]
pub(super) struct SummaryCommit {
    pub covered_seq: i64,
    pub content_revision_hash: String,
    pub budget_profile_hash: String,
    pub budget_context_tokens: usize,
    pub budget_reserve_tokens: usize,
    pub summary: String,
}

impl CloudCatalog {
    pub(super) fn db(&self) -> toasty::Db {
        self.db.clone()
    }

    pub(super) fn watch(&self) -> watch::Receiver<()> {
        self.changes.subscribe()
    }

    #[cfg(target_os = "linux")]
    pub(super) async fn all_chat_ids(&self) -> Result<HashSet<Uuid>, ApiError> {
        let mut db = self.db();
        let rows = toasty::sql::query("SELECT DISTINCT id FROM chats")
            .exec(&mut db)
            .await
            .map_err(|_| unavailable())?;
        let mut ids = HashSet::with_capacity(rows.len());
        for row in &rows {
            let id = text_field(row, 0)?;
            ids.insert(Uuid::parse_str(&id).map_err(|_| unavailable())?);
        }
        Ok(ids)
    }

    pub(super) async fn checkpoint_wal(&self) {
        let _guard = self.writer.lock().await;
        let mut db = self.db();
        let _ = toasty::sql::query("PRAGMA wal_checkpoint(TRUNCATE)")
            .exec(&mut db)
            .await;
    }

    pub(super) fn watch_catalog(&self, owner: &str) -> watch::Receiver<()> {
        self.catalog_changes.watch(owner)
    }

    pub(super) fn notify_owner(&self, owner: &str) {
        self.changes.send_replace(());
        self.catalog_changes.notify(owner);
    }

    pub(super) async fn replay(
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

    pub(super) async fn chat_exists(&self, owner: &str, chat: Uuid) -> Result<(), ApiError> {
        let mut db = self.db();
        let rows = toasty::sql::query("SELECT 1 FROM chats WHERE owner = ?1 AND id = ?2")
            .bind(owner.to_owned())
            .bind(chat.to_string())
            .exec(&mut db)
            .await
            .map_err(|_| unavailable())?;
        if rows.is_empty() {
            return Err(ApiError(StatusCode::NOT_FOUND, CHAT_NOT_FOUND));
        }
        Ok(())
    }

    #[cfg(target_os = "linux")]
    pub(super) async fn validate_turn_admission(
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
    pub(super) async fn commit_turn(
        self,
        owner: String,
        chat: Uuid,
        expected_seq: i64,
        events: Vec<Event>,
        meta: TurnCommitMeta,
    ) -> Result<Vec<SessionEvent>, ApiError> {
        let _guard = self.writer.clone().lock_owned().await;
        let changes = self.changes.clone();
        let owner_changes = owner.clone();
        let mut db = self.db();
        let committed = commit_events(&mut db, owner, chat, expected_seq, events, meta).await?;
        changes.send_replace(());
        self.catalog_changes.notify(&owner_changes);
        Ok(committed)
    }

    pub(super) async fn create_chat(
        &self,
        owner: String,
        requested_id: Option<Uuid>,
        project_id: Option<Uuid>,
        title: String,
    ) -> Result<ChatRecord, ApiError> {
        let _guard = self.writer.lock().await;
        let mut db = self.db();
        let mut transaction = immediate_transaction(&mut db).await?;
        let project_text = project_id.map(|id| id.to_string());
        if let Some(project) = &project_text {
            ensure_project_exists(&mut transaction, &owner, project).await?;
        }
        if let Some(requested) = requested_id {
            let rows = toasty::sql::query(
                "SELECT c.id, c.project_id, c.title, c.created_at_ms FROM chat_creation_requests r JOIN chats c ON c.owner = r.owner AND c.id = r.chat_id WHERE r.owner = ?1 AND r.request_id = ?2",
            )
            .bind(owner.clone())
            .bind(requested.to_string())
            .exec(&mut transaction)
            .await
            .map_err(|_| unavailable())?;
            if let Some(row) = rows.first() {
                let id = text_field(row, 0)?;
                let existing_project = optional_text(row, 1)?;
                let existing_title = text_field(row, 2)?;
                if existing_project != project_text || existing_title != title {
                    return Err(ApiError(
                        StatusCode::CONFLICT,
                        CHAT_CREATION_REQUEST_CONFLICT,
                    ));
                }
                let record = ChatRecord {
                    id: Uuid::parse_str(&id).map_err(|_| unavailable())?,
                    project_id: existing_project
                        .map(|value| Uuid::parse_str(&value).map_err(|_| unavailable()))
                        .transpose()?,
                    title: existing_title,
                    created_at_ms: int_field(row, 3)?,
                };
                transaction.commit().await.map_err(|_| unavailable())?;
                return Ok(record);
            }
        }
        let record = ChatRecord {
            id: Uuid::new_v4(),
            project_id,
            title,
            created_at_ms: now_ms(),
        };
        orm::ChatRow::create()
            .owner(owner.clone())
            .id(record.id.to_string())
            .project_id(project_text)
            .title(record.title.clone())
            .created_at_ms(record.created_at_ms)
            .exec(&mut transaction)
            .await
            .map_err(|_| unavailable())?;
        if let Some(requested) = requested_id {
            orm::ChatCreationRequestRow::create()
                .owner(owner.clone())
                .request_id(requested.to_string())
                .chat_id(record.id.to_string())
                .exec(&mut transaction)
                .await
                .map_err(|_| unavailable())?;
        }
        transaction.commit().await.map_err(|_| unavailable())?;
        self.catalog_changes.notify(&owner);
        Ok(record)
    }

    pub(super) async fn delete_chat(&self, owner: String, chat: Uuid) -> Result<(), ApiError> {
        let _guard = self.writer.lock().await;
        let mut db = self.db();
        let mut transaction = immediate_transaction(&mut db).await?;
        let chat_key = chat.to_string();
        let rows = toasty::sql::query("SELECT 1 FROM chats WHERE owner = ?1 AND id = ?2")
            .bind(owner.clone())
            .bind(chat_key.clone())
            .exec(&mut transaction)
            .await
            .map_err(|_| unavailable())?;
        if rows.is_empty() {
            return Err(ApiError(StatusCode::NOT_FOUND, CHAT_NOT_FOUND));
        }
        delete_chat_rows(&mut transaction, &owner, &chat_key).await?;
        let deleted = toasty::sql::statement("DELETE FROM chats WHERE owner = ?1 AND id = ?2")
            .bind(owner.clone())
            .bind(chat_key)
            .exec(&mut transaction)
            .await
            .map_err(|_| unavailable())?;
        if deleted != 1 {
            return Err(unavailable());
        }
        transaction.commit().await.map_err(|_| unavailable())?;
        self.notify_owner(&owner);
        Ok(())
    }

    pub(super) async fn list_chats(
        &self,
        owner: String,
        page: CatalogPage,
    ) -> Result<Vec<ChatRecord>, ApiError> {
        let mut db = self.db();
        let rows = match page.project_id {
            Some(project) => toasty::sql::query(
                "SELECT id, project_id, title, created_at_ms FROM chats WHERE owner = ?1 AND project_id = ?5 AND created_at_ms <= ?2 AND (created_at_ms < ?2 OR id < ?3) ORDER BY created_at_ms DESC, id DESC LIMIT ?4",
            )
            .bind(owner)
            .bind(page.created_at_ms)
            .bind(page.id)
            .bind(page.limit)
            .bind(project.to_string())
            .exec(&mut db)
            .await
            .map_err(|_| unavailable())?,
            None => toasty::sql::query(
                "SELECT id, project_id, title, created_at_ms FROM chats WHERE owner = ?1 AND created_at_ms <= ?2 AND (created_at_ms < ?2 OR id < ?3) ORDER BY created_at_ms DESC, id DESC LIMIT ?4",
            )
            .bind(owner)
            .bind(page.created_at_ms)
            .bind(page.id)
            .bind(page.limit)
            .exec(&mut db)
            .await
            .map_err(|_| unavailable())?,
        };
        let mut chats = Vec::new();
        for row in &rows {
            let id = text_field(row, 0)?;
            let project = optional_text(row, 1)?;
            chats.push(ChatRecord {
                id: Uuid::parse_str(&id).map_err(|_| unavailable())?,
                project_id: project
                    .map(|value| Uuid::parse_str(&value).map_err(|_| unavailable()))
                    .transpose()?,
                title: text_field(row, 2)?,
                created_at_ms: int_field(row, 3)?,
            });
        }
        Ok(chats)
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
    let mut committed = Vec::with_capacity(events.len());
    for (offset, event) in (1..).zip(events) {
        let seq = current_seq.checked_add(offset).ok_or_else(unavailable)?;
        let payload = serde_json::to_string(&event).map_err(|_| unavailable())?;
        orm::ChatEventRow::create()
            .owner(owner.clone())
            .chat_id(chat_key.clone())
            .seq(seq)
            .payload(payload)
            .exec(&mut transaction)
            .await
            .map_err(|_| unavailable())?;
        committed.push(SessionEvent {
            logical_session_id: chat,
            seq,
            event,
        });
    }
    let start_seq = committed
        .first()
        .map(|event| event.seq)
        .unwrap_or(current_seq);
    let end_seq = committed
        .last()
        .map(|event| event.seq)
        .unwrap_or(current_seq);
    let answer_seq = committed
        .iter()
        .rev()
        .find(|event| {
            matches!(&event.event, Event::AgentUpdate { update } if matches!(
                update.get("sessionUpdate").and_then(serde_json::Value::as_str),
                Some("agent_message" | "agent_message_chunk")
            ) && update.pointer("/content/text").is_some())
        })
        .map(|event| event.seq)
        .unwrap_or(end_seq);
    let rows = toasty::sql::query(
        "SELECT index_hash FROM chat_turn_index_state WHERE owner = ?1 AND chat_id = ?2",
    )
    .bind(owner.clone())
    .bind(chat_key.clone())
    .exec(&mut transaction)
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
        .owner(owner.clone())
        .chat_id(chat_key.clone())
        .turn_id(meta.turn_id.to_string())
        .start_seq(start_seq)
        .end_seq(end_seq)
        .answer_seq(answer_seq)
        .harness(Some(meta.harness.clone()))
        .model(Some(meta.model.clone()))
        .native_session_id(Some(meta.native_session_id.clone()))
        .index_version(2)
        .exec(&mut transaction)
        .await
        .map_err(|_| unavailable())?;
    orm::ChatTurnIndexStateRow::upsert_by_owner_and_chat_id(owner.clone(), chat_key.clone())
        .head(end_seq)
        .index_hash(index_hash)
        .index_version(2)
        .exec(&mut transaction)
        .await
        .map_err(|_| unavailable())?;
    orm::ChatTurnBindingRow::create()
        .owner(owner.clone())
        .chat_id(chat_key.clone())
        .seq(start_seq)
        .harness(meta.harness.clone())
        .model(meta.model.clone())
        .native_session_id(meta.native_session_id.clone())
        .exec(&mut transaction)
        .await
        .map_err(|_| unavailable())?;
    if let Some(summary) = &meta.summary {
        orm::ChatContextSummaryRow::upsert_by_owner_and_chat_id(owner.clone(), chat_key.clone())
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
            .exec(&mut transaction)
            .await
            .map_err(|_| unavailable())?;
    }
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
        .bind(owner.clone())
        .bind(chat_key.clone())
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
            .exec(&mut transaction)
            .await
            .map_err(|_| unavailable())?;
        if updated != 1 {
            return Err(unavailable());
        }
    }
    transaction.commit().await.map_err(|_| unavailable())?;
    Ok(committed)
}

pub(super) async fn delete_chat_rows(
    executor: &mut dyn toasty::Executor,
    owner: &str,
    chat_key: &str,
) -> Result<(), ApiError> {
    for statement in CHAT_CHILD_DELETE_STATEMENTS {
        toasty::sql::statement(*statement)
            .bind(owner.to_owned())
            .bind(chat_key.to_owned())
            .exec(&mut *executor)
            .await
            .map_err(|_| unavailable())?;
    }
    Ok(())
}

pub(super) async fn ensure_project_exists(
    executor: &mut dyn toasty::Executor,
    owner: &str,
    project_key: &str,
) -> Result<(), ApiError> {
    let rows = toasty::sql::query("SELECT 1 FROM chat_projects WHERE owner = ?1 AND id = ?2")
        .bind(owner.to_owned())
        .bind(project_key.to_owned())
        .exec(executor)
        .await
        .map_err(|_| unavailable())?;
    if rows.is_empty() {
        return Err(ApiError(StatusCode::NOT_FOUND, PROJECT_NOT_FOUND));
    }
    Ok(())
}

pub(super) async fn chat_instructions(
    executor: &mut dyn toasty::Executor,
    owner: String,
    chat: String,
) -> Result<String, ApiError> {
    let (instructions, _) =
        super::store_helpers::chat_project_context(executor, owner, chat).await?;
    Ok(instructions)
}
