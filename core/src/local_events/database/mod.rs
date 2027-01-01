use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use acpc_protocol::events::{Event, SessionEvent};
use acpc_protocol::local_sessions::LocalSessionSummary;
use acpc_protocol::session_path::absolute_wire_path;
use anyhow::{anyhow, bail, ensure};
use tokio::sync::{Mutex, Notify};
use tokio_util::task::TaskTracker;
use uuid::Uuid;

use super::binding::StoredBinding;
use super::history::EventSubscription;
use super::history::write_status::WriteStatus;
use super::history::writer;
use super::orm;
use super::session_lease::{self, SessionLease};
use crate::db::{connect_memory, ensure_schema_version, open_file, prepare_database_path};
use crate::diagnostics::{Operation, Timed, Timing};
use crate::failure::Failure;

const HISTORY_CHECKPOINT_GRACE: Duration = Duration::from_secs(2);
const INSERTED_ROWS_PER_STATEMENT: usize = 32;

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
    pub(super) write_status: Arc<WriteStatus>,
    pub(super) lease_owners: Arc<StdMutex<HashSet<Uuid>>>,
    pub(super) history_cache_lock: Arc<Mutex<()>>,
    checkpoint_schedules: Arc<StdMutex<HashMap<Uuid, CheckpointSchedule>>>,
    history_checkpoints: TaskTracker,
    abandon_history_checkpoints: Arc<Notify>,
    data_dir: Option<PathBuf>,
}

mod deletes;
mod events;
mod sessions;
mod unsaved_history;

impl LocalEventStore {
    pub async fn open(data_dir: &Path) -> anyhow::Result<Self> {
        let dir = data_dir.to_path_buf();
        let (database_path, canonical) = tokio::task::spawn_blocking(move || {
            let database_path = prepare_database_path(&dir, "acpc.db")?;
            let canonical = dunce::canonicalize(&dir)?;
            Ok::<_, anyhow::Error>((database_path, canonical))
        })
        .await
        .map_err(|_| anyhow!("database path preparation failed"))??;
        let db = open_file(
            &database_path,
            &super::schema::MIGRATION_PLAN,
            orm::models(),
        )
        .await?;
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
        let write_status = Arc::new(WriteStatus::new());
        let writer_tx =
            writer::spawn_writer(db.clone(), Arc::clone(&writer), Arc::clone(&write_status));
        Self {
            db,
            writer,
            changes,
            writer_tx,
            write_status,
            lease_owners: Arc::new(StdMutex::new(HashSet::new())),
            history_cache_lock: Arc::new(Mutex::new(())),
            checkpoint_schedules: Arc::new(StdMutex::new(HashMap::new())),
            history_checkpoints: TaskTracker::new(),
            abandon_history_checkpoints: Arc::new(Notify::new()),
            data_dir,
        }
    }

    async fn initialize(&self) -> anyhow::Result<()> {
        let mut db = self.db.clone();
        toasty::sql::statement(
            "INSERT OR IGNORE INTO local_settings (
                id, tier_mode, delegation_timeout_secs,
                storage_max_sessions, storage_max_session_age_days, storage_max_db_bytes
            ) VALUES (1, 'solo', 0, 0, 0, 0)",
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
        let finished = self.history_checkpoints.wait();
        if tokio::time::timeout(HISTORY_CHECKPOINT_GRACE, finished)
            .await
            .is_err()
        {
            self.abandon_history_checkpoints.notify_waiters();
            self.history_checkpoints.wait().await;
        }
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
        tokio::spawn(async move { write_alone(&writer, operation(db)).await })
            .await
            .map_err(|error| anyhow!("local store write stopped: {error}"))?
    }

    pub(crate) fn mark_ephemeral_owner(&self, logical_session_id: Uuid) {
        self.lease_owners
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(logical_session_id);
    }

    pub(crate) fn unmark_ephemeral_owner(&self, logical_session_id: Uuid) {
        self.lease_owners
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(&logical_session_id);
    }

    pub(crate) fn owns_lease(&self, logical_session_id: Uuid) -> bool {
        self.lease_owners
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .contains(&logical_session_id)
    }
}

#[expect(
    clippy::await_holding_invalid_type,
    reason = "SQLite takes one writer, and waiting here is cheaper than being refused"
)]
pub(super) async fn write_alone<Output>(
    writer: &Mutex<()>,
    writing: impl Future<Output = anyhow::Result<Output>>,
) -> anyhow::Result<Output> {
    let _guard = writer.lock().await;
    let timing = Timing::start(Operation::SessionWrite);
    let written = writing.await;
    timing.end(Timed::ended(&written));
    written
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

pub(crate) struct EncodedEvent {
    pub(crate) event: Event,
    pub(crate) payload: String,
}

impl EncodedEvent {
    pub(crate) fn new(event: Event) -> anyhow::Result<Self> {
        let payload =
            serde_json::to_string(&event).map_err(|_| anyhow!("failed to encode session event"))?;
        Ok(Self { event, payload })
    }
}

pub(crate) fn numbered_events(
    logical_session_id: Uuid,
    first_seq: i64,
    events: Vec<EncodedEvent>,
) -> Arc<[SessionEvent]> {
    (first_seq..)
        .zip(events)
        .map(|(seq, encoded)| SessionEvent {
            logical_session_id,
            seq,
            event: encoded.event,
        })
        .collect()
}

pub(super) fn ends_a_turn(event: &SessionEvent) -> bool {
    matches!(
        event.event,
        Event::PromptFinished { .. } | Event::PromptCancelled { .. } | Event::PromptFailed { .. }
    )
}

pub(super) async fn insert_events(
    executor: &mut dyn toasty::Executor,
    key: &str,
    first_seq: i64,
    events: &[EncodedEvent],
) -> anyhow::Result<()> {
    let mut next_seq = first_seq;
    for rows in events.chunks(INSERTED_ROWS_PER_STATEMENT) {
        let values = vec!["(?, ?, ?, ?)"; rows.len()].join(", ");
        let mut insert = toasty::sql::statement(format!(
            "INSERT INTO session_events (logical_session_id, seq, kind, payload) VALUES {values}"
        ));
        for row in rows {
            insert = insert
                .bind(key)
                .bind(next_seq)
                .bind(event_kind(&row.event))
                .bind(row.payload.as_str());
            next_seq = next_seq
                .checked_add(1)
                .ok_or_else(|| anyhow!("session event sequence overflow"))?;
        }
        insert.exec(executor).await?;
    }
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
    let rows = toasty::sql::query(
        "SELECT seq FROM session_events WHERE logical_session_id = ?1 ORDER BY seq DESC LIMIT 1",
    )
    .bind(key)
    .exec(executor)
    .await?;
    rows.first().map_or(Ok(0), |row| {
        row.as_record()
            .and_then(|record| record.fields.first())
            .and_then(crate::db::value_as_i64)
            .ok_or_else(|| anyhow!("session event number is not a number"))
    })
}

pub(super) async fn append_batch_tx(
    db: &mut toasty::Db,
    logical_session_id: Uuid,
    events: &[EncodedEvent],
) -> anyhow::Result<i64> {
    let mut transaction = immediate_transaction(db).await?;
    let key = logical_session_id.to_string();
    ensure!(
        session_exists(&mut transaction, &key).await?,
        "unknown logical session"
    );
    let first_seq = append_events(&mut transaction, &key, events).await?;
    if let Some(folder) = events
        .iter()
        .rev()
        .find_map(|encoded| bound_folder(&encoded.event))
    {
        record_folder(&mut transaction, &key, folder).await?;
    }
    if events.iter().any(|encoded| marks_activity(&encoded.event)) {
        record_activity(&mut transaction, &key).await?;
    }
    transaction.commit().await?;
    Ok(first_seq)
}

pub(super) async fn append_events(
    executor: &mut dyn toasty::Executor,
    key: &str,
    events: &[EncodedEvent],
) -> anyhow::Result<i64> {
    let first_seq = latest_seq(executor, key)
        .await?
        .checked_add(1)
        .ok_or_else(|| anyhow!("session event sequence overflow"))?;
    insert_events(executor, key, first_seq, events).await?;
    Ok(first_seq)
}

fn marks_activity(event: &Event) -> bool {
    matches!(
        event,
        Event::HarnessBound { .. } | Event::PromptSubmitted { .. }
    )
}

fn bound_folder(event: &Event) -> Option<&str> {
    match event {
        Event::HarnessBound { cwd, .. } => cwd.as_deref(),
        _ => None,
    }
}

async fn record_folder(
    executor: &mut dyn toasty::Executor,
    key: &str,
    folder: &str,
) -> anyhow::Result<()> {
    toasty::sql::statement("UPDATE sessions SET cwd = ?1 WHERE logical_session_id = ?2")
        .bind(folder)
        .bind(key)
        .exec(executor)
        .await?;
    Ok(())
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
