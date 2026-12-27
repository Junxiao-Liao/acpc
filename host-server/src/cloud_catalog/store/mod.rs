#[cfg(target_os = "linux")]
use std::collections::HashSet;
use std::path::Path;

use axum::http::StatusCode;
use tokio::sync::{mpsc, watch};
use uuid::Uuid;

mod chats;
mod controls;
mod events;
mod sign_ins;
pub(super) mod writer;

use self::writer::{CatalogWrite, CatalogWriter, RecordWrite, start_writer};
use super::changes::CatalogChanges;
#[cfg(target_os = "linux")]
use super::chat_turns::effort_options::EffortLearner;
#[cfg(target_os = "linux")]
use super::chat_turns::live_turns::LiveTurns;
use super::strings::PROJECT_NOT_FOUND;
#[cfg(target_os = "linux")]
use super::turn_admission::TurnAdmission;
use crate::ApiError;

pub(crate) use super::store_helpers::{now_ms, stale_cursor, unavailable};

const CHAT_CHILD_DELETE_STATEMENTS: &[&str] = &[
    "DELETE FROM chat_events WHERE owner = ?1 AND chat_id = ?2",
    "DELETE FROM chat_creation_requests WHERE owner = ?1 AND chat_id = ?2",
    "DELETE FROM chat_control_preferences WHERE owner = ?1 AND chat_id = ?2",
    "DELETE FROM chat_prompt_attempts WHERE owner = ?1 AND chat_id = ?2",
    "DELETE FROM chat_context_summaries WHERE owner = ?1 AND chat_id = ?2",
    "DELETE FROM chat_turn_bindings WHERE owner = ?1 AND chat_id = ?2",
    "DELETE FROM chat_turn_index_state WHERE owner = ?1 AND chat_id = ?2",
    "DELETE FROM chat_turn_index WHERE owner = ?1 AND chat_id = ?2",
    "DELETE FROM chat_settings WHERE owner = ?1 AND chat_id = ?2",
];

#[derive(Clone)]
pub(crate) struct CatalogNotices {
    chats: watch::Sender<()>,
    catalog: CatalogChanges,
}

impl CatalogNotices {
    fn new() -> Self {
        Self {
            chats: watch::channel(()).0,
            catalog: CatalogChanges::default(),
        }
    }

    #[cfg(target_os = "linux")]
    fn notify_chats(&self) {
        self.chats.send_replace(());
    }

    pub(super) fn notify_catalog(&self, owner: &str) {
        self.catalog.notify(owner);
    }

    pub(super) fn notify_owner(&self, owner: &str) {
        self.chats.send_replace(());
        self.notify_catalog(owner);
    }
}

#[derive(Clone)]
pub(super) struct CloudCatalog {
    db: toasty::Db,
    writes: mpsc::Sender<CatalogWrite>,
    notices: CatalogNotices,
    #[cfg(target_os = "linux")]
    pub(super) live_turns: LiveTurns,
    #[cfg(target_os = "linux")]
    pub(super) turn_admission: TurnAdmission,
    #[cfg(target_os = "linux")]
    pub(super) effort_learner: EffortLearner,
}

pub(super) async fn open(path: &Path) -> anyhow::Result<CloudCatalog> {
    super::path::validate(path)?;
    let db = acpc_core::db::open_file(path, &super::schema::MIGRATION_PLAN, super::orm::models())
        .await?;
    Ok(over(db))
}

#[cfg(target_os = "linux")]
fn over(db: toasty::Db) -> CloudCatalog {
    let notices = CatalogNotices::new();
    CloudCatalog {
        writes: start_writer(db.clone(), notices.clone()),
        db,
        notices,
        live_turns: LiveTurns::default(),
        turn_admission: TurnAdmission::default(),
        effort_learner: EffortLearner::start(),
    }
}

#[cfg(not(target_os = "linux"))]
fn over(db: toasty::Db) -> CloudCatalog {
    let notices = CatalogNotices::new();
    CloudCatalog {
        writes: start_writer(db.clone(), notices.clone()),
        db,
        notices,
    }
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
    pub request_id: Uuid,
    pub status: &'static str,
    pub error: Option<String>,
    pub binding: Option<TurnBinding>,
    pub summary: Option<SummaryCommit>,
}

#[cfg(target_os = "linux")]
#[derive(Clone)]
pub(super) struct TurnBinding {
    pub harness: String,
    pub model: String,
    pub native_session_id: String,
}

#[derive(Clone)]
pub(super) struct SummaryCommit {
    pub harness: String,
    pub model: String,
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
        self.notices.chats.subscribe()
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
        let _ = self
            .write(|reply| CatalogWrite::Record(RecordWrite::CheckpointLog { reply }))
            .await;
    }

    pub(super) fn watch_catalog(&self, owner: &str) -> watch::Receiver<()> {
        self.notices.catalog.watch(owner)
    }

    #[cfg(target_os = "linux")]
    pub(super) fn notify_owner(&self, owner: &str) {
        self.notices.notify_owner(owner);
    }
}

impl CatalogWriter {
    async fn checkpoint_log(&self) -> Result<(), ApiError> {
        toasty::sql::query("PRAGMA wal_checkpoint(TRUNCATE)")
            .exec(&mut self.db())
            .await
            .map_err(|_| unavailable())?;
        Ok(())
    }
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
