use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use acpc_protocol::events::{Event, SessionEvent};
use acpc_protocol::local_sessions::LocalSessionSummary;
use acpc_protocol::session_path::absolute_wire_path;
use anyhow::{anyhow, bail, ensure};
use tokio::sync::Mutex;
use tokio_util::task::TaskTracker;
use uuid::Uuid;

use super::binding::StoredBinding;
use super::history::EventSubscription;
use super::history::writer::{self, WriteShared};
use super::orm;
use super::session_lease::{self, SessionLease};
use crate::db::{connect_file, connect_memory, ensure_schema_version, prepare_database_path};
use crate::driver_error::DriverError;

const HISTORY_CHECKPOINT_GRACE: Duration = Duration::from_secs(2);

#[derive(Default)]
struct CheckpointSchedule {
    running: bool,
    pending: bool,
}

#[derive(Clone)]
pub struct LocalEventStore {
    pub(super) db: toasty::Db,
    pub(super) writer: Arc<Mutex<()>>,
    pub(super) changes: tokio::sync::watch::Sender<()>,
    pub(super) writer_tx: tokio::sync::mpsc::Sender<writer::Write>,
    pub(super) write_shared: Arc<WriteShared>,
    pub(super) lease_owners: Arc<StdMutex<HashSet<Uuid>>>,
    pub(super) history_cache_lock: Arc<Mutex<()>>,
    checkpoint_schedules: Arc<StdMutex<HashMap<Uuid, CheckpointSchedule>>>,
    history_checkpoints: TaskTracker,
    data_dir: Option<PathBuf>,
}

mod deletes;
mod events;
mod sessions;

impl LocalEventStore {
    pub async fn open(data_dir: &Path) -> anyhow::Result<Self> {
        let dir = data_dir.to_path_buf();
        let (database_path, canonical) = tokio::task::spawn_blocking(move || {
            let database_path = prepare_database_path(&dir, "acpc.db")?;
            let canonical = std::fs::canonicalize(&dir)?;
            Ok::<_, anyhow::Error>((database_path, canonical))
        })
        .await
        .map_err(|_| anyhow!("database path preparation failed"))??;
        crate::db::migrate_file(&database_path, &super::schema::MIGRATION_PLAN).await?;
        let db = connect_file(&database_path, orm::models()).await?;
        let store = Self::from_database(db, Some(canonical));
        store.initialize().await?;
        store.sweep_session_leases().await;
        Ok(store)
    }

    pub async fn open_ephemeral() -> anyhow::Result<Self> {
        let mut db = connect_memory(orm::models()).await?;
        ensure_schema_version(&mut db, &super::schema::MIGRATION_PLAN).await?;
        let store = Self::from_database(db, None);
        store.initialize().await?;
        Ok(store)
    }

    fn from_database(db: toasty::Db, data_dir: Option<PathBuf>) -> Self {
        let (changes, _) = tokio::sync::watch::channel(());
        let writer = Arc::new(Mutex::new(()));
        let write_shared = Arc::new(WriteShared::new());
        let writer_tx = writer::spawn_writer(
            db.clone(),
            Arc::clone(&writer),
            Arc::clone(&write_shared),
            changes.clone(),
        );
        Self {
            db,
            writer,
            changes,
            writer_tx,
            write_shared,
            lease_owners: Arc::new(StdMutex::new(HashSet::new())),
            history_cache_lock: Arc::new(Mutex::new(())),
            checkpoint_schedules: Arc::new(StdMutex::new(HashMap::new())),
            history_checkpoints: TaskTracker::new(),
            data_dir,
        }
    }

    async fn initialize(&self) -> anyhow::Result<()> {
        let mut db = self.db.clone();
        toasty::sql::statement(
            "INSERT OR IGNORE INTO local_settings (id, tier_mode) VALUES (1, 'solo')",
        )
        .exec(&mut db)
        .await?;
        Ok(())
    }

    async fn sweep_session_leases(&self) {
        let Some(root) = self.data_dir.as_deref() else {
            return;
        };
        let Ok(mut entries) = tokio::fs::read_dir(root.join("session-leases")).await else {
            return;
        };
        let now = SystemTime::now();
        let mut db = self.db.clone();
        while let Some(entry) = entries.next_entry().await.ok().flatten() {
            let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            let Ok(id) = Uuid::parse_str(&name) else {
                continue;
            };
            let expired = entry
                .metadata()
                .await
                .ok()
                .and_then(|metadata| metadata.modified().ok())
                .and_then(|modified| now.duration_since(modified).ok())
                .is_some_and(|age| age >= Duration::from_secs(60 * 60));
            let deleted = !session_exists(&mut db, &id.to_string())
                .await
                .unwrap_or(false);
            if expired || deleted {
                let path = entry.path();
                let _ = tokio::task::spawn_blocking(move || {
                    session_lease::remove_if_unlocked(&path);
                })
                .await;
            }
        }
    }

    pub(super) fn db(&self) -> toasty::Db {
        self.db.clone()
    }

    pub fn data_dir(&self) -> Option<&Path> {
        self.data_dir.as_deref()
    }

    pub fn watch(&self) -> tokio::sync::watch::Receiver<()> {
        self.changes.subscribe()
    }

    pub async fn checkpoint_wal(&self) {
        if self.data_dir.is_none() {
            return;
        }
        let _ = self.flush_pending_writes().await;
        self.finish_history_checkpoints().await;
        let _ = self
            .write_exclusively(async move |mut db| {
                toasty::sql::query("PRAGMA wal_checkpoint(TRUNCATE)")
                    .exec(&mut db)
                    .await?;
                Ok(())
            })
            .await;
    }

    async fn finish_history_checkpoints(&self) {
        self.history_checkpoints.close();
        let _ =
            tokio::time::timeout(HISTORY_CHECKPOINT_GRACE, self.history_checkpoints.wait()).await;
    }

    pub(super) async fn write_exclusively<Output, Operation, Running>(
        &self,
        operation: Operation,
    ) -> anyhow::Result<Output>
    where
        Operation: FnOnce(toasty::Db) -> Running + Send + 'static,
        Running: Future<Output = anyhow::Result<Output>> + Send + 'static,
        Output: Send + 'static,
    {
        let writer = Arc::clone(&self.writer);
        let db = self.db();
        tokio::spawn(async move {
            let _guard = writer.lock_owned().await;
            operation(db).await
        })
        .await
        .map_err(|error| anyhow!("local store write stopped: {error}"))?
    }

    pub async fn flush_pending_writes(&self) -> anyhow::Result<()> {
        writer::send_flush(&self.writer_tx).await
    }

    pub(crate) fn mark_ephemeral_owner(&self, logical_session_id: Uuid) {
        self.lease_owners
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(logical_session_id);
    }

    pub(crate) fn unmark_ephemeral_owner(&self, logical_session_id: Uuid) {
        self.lease_owners
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(&logical_session_id);
    }

    pub(crate) fn owns_lease(&self, logical_session_id: Uuid) -> bool {
        self.lease_owners
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .contains(&logical_session_id)
    }
}

pub(crate) fn now_ms() -> anyhow::Result<i64> {
    Ok(i64::try_from(
        SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis(),
    )?)
}

pub(super) fn event_kind(event: &Event) -> &'static str {
    match event {
        Event::SessionCreated => "session_created",
        Event::HarnessBound { .. } => "harness_bound",
        Event::HandoffCompiled { .. } => "handoff_compiled",
        Event::PromptQueued { .. } => "prompt_queued",
        Event::PromptSubmitted { .. } => "prompt_submitted",
        Event::AgentUpdate { .. } => "agent_update",
        Event::OrchestrationUpdate { .. } => "orchestration_update",
        Event::PromptCancelRequested { .. } => "prompt_cancel_requested",
        Event::PromptCancelled { .. } => "prompt_cancelled",
        Event::PromptFinished { .. } => "prompt_finished",
        Event::PromptFailed { .. } => "prompt_failed",
        Event::QueuedPromptDiscarded { .. } => "queued_prompt_discarded",
        Event::PermissionRequested { .. } => "permission_requested",
        Event::PermissionResolved { .. } => "permission_resolved",
        Event::PermissionWithdrawn { .. } => "permission_withdrawn",
        Event::ElicitationRequested { .. } => "elicitation_requested",
        Event::ElicitationResolved { .. } => "elicitation_resolved",
    }
}

pub(super) async fn immediate_transaction<'db>(
    db: &'db mut toasty::Db,
) -> anyhow::Result<toasty::Transaction<'db>> {
    Ok(db
        .transaction_builder()
        .mode(toasty_core::driver::operation::TransactionMode::Immediate)
        .begin()
        .await?)
}

pub(super) async fn insert_event(
    executor: &mut dyn toasty::Executor,
    key: &str,
    event: &SessionEvent,
) -> anyhow::Result<()> {
    let payload = serde_json::to_string(&event.event)
        .map_err(|_| anyhow!("failed to encode session event"))?;
    let kind = event_kind(&event.event);
    orm::SessionEventRow::create()
        .logical_session_id(key.to_owned())
        .seq(event.seq)
        .kind(kind.to_owned())
        .payload(payload)
        .exec(executor)
        .await?;
    Ok(())
}

pub(super) async fn session_exists(
    executor: &mut dyn toasty::Executor,
    key: &str,
) -> anyhow::Result<bool> {
    let rows = toasty::sql::query("SELECT 1 FROM sessions WHERE logical_session_id = ?1")
        .bind(key)
        .exec(executor)
        .await?;
    Ok(!rows.is_empty())
}

pub(super) async fn latest_seq(
    executor: &mut dyn toasty::Executor,
    key: &str,
) -> anyhow::Result<i64> {
    let row = orm::SessionEventRow::filter_by_logical_session_id(key.to_owned())
        .order_by(orm::SessionEventRow::fields().seq().desc())
        .first()
        .exec(executor)
        .await?;
    Ok(row.map_or(0, |row| row.seq))
}

pub(super) async fn append_batch_tx(
    db: &mut toasty::Db,
    logical_session_id: Uuid,
    events: Vec<Event>,
) -> anyhow::Result<Vec<SessionEvent>> {
    let mut transaction = immediate_transaction(db).await?;
    let key = logical_session_id.to_string();
    ensure!(
        session_exists(&mut transaction, &key).await?,
        "unknown logical session"
    );
    let mut last_seq = latest_seq(&mut transaction, &key).await?;
    let mut committed = Vec::with_capacity(events.len());
    for event in events {
        last_seq = last_seq
            .checked_add(1)
            .ok_or_else(|| anyhow!("session event sequence overflow"))?;
        let event = SessionEvent {
            logical_session_id,
            seq: last_seq,
            event,
        };
        insert_event(&mut transaction, &key, &event).await?;
        committed.push(event);
    }
    if committed.iter().any(|event| marks_activity(&event.event)) {
        record_activity(&mut transaction, &key).await?;
    }
    transaction.commit().await?;
    Ok(committed)
}

fn marks_activity(event: &Event) -> bool {
    matches!(
        event,
        Event::HarnessBound { .. } | Event::PromptSubmitted { .. }
    )
}

async fn record_activity(executor: &mut dyn toasty::Executor, key: &str) -> anyhow::Result<()> {
    toasty::sql::statement(
        "UPDATE sessions SET last_activity_ms = ?1 WHERE logical_session_id = ?2",
    )
    .bind(now_ms()?)
    .bind(key)
    .exec(executor)
    .await?;
    Ok(())
}
