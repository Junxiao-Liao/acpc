use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use acpc_protocol::events::{Event, SessionEvent};
use acpc_protocol::local_sessions::LocalSessionSummary;
use acpc_protocol::session_path::absolute_wire_path;
use anyhow::{anyhow, bail, ensure};
use tokio::sync::Mutex;
use uuid::Uuid;

use super::binding::StoredBinding;
use super::history::EventSubscription;
use super::history::writer::{self, WriteShared};
use super::orm;
use super::session_lease::{self, SessionLease};
use crate::db::{connect_file, connect_memory, ensure_schema_version, prepare_database_path};
use crate::driver_error::DriverError;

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
    data_dir: Option<PathBuf>,
}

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
        let mut entries = match tokio::fs::read_dir(root.join("session-leases")).await {
            Ok(entries) => entries,
            Err(_) => return,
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
        let _guard = self.writer.lock().await;
        let mut db = self.db.clone();
        let _ = toasty::sql::query("PRAGMA wal_checkpoint(TRUNCATE)")
            .exec(&mut db)
            .await;
    }

    pub async fn reclaim_space(&self) {
        if self.data_dir.is_none() {
            return;
        }
        let _guard = self.writer.lock().await;
        let mut db = self.db.clone();
        let _ = toasty::sql::query("PRAGMA incremental_vacuum(200)")
            .exec(&mut db)
            .await;
        let _ = toasty::sql::query("PRAGMA wal_checkpoint(TRUNCATE)")
            .exec(&mut db)
            .await;
    }

    pub async fn flush_pending_writes(&self) -> anyhow::Result<()> {
        writer::send_flush(&self.writer_tx).await
    }

    pub async fn delete_session(&self, logical_session_id: Uuid) -> anyhow::Result<bool> {
        self.flush_pending_writes().await?;
        self.delete_session_flushed(logical_session_id).await
    }

    pub(crate) async fn delete_session_flushed(
        &self,
        logical_session_id: Uuid,
    ) -> anyhow::Result<bool> {
        let _guard = self.writer.lock().await;
        let mut db = self.db.clone();
        let mut transaction = immediate_transaction(&mut db).await?;
        let key = logical_session_id.to_string();
        if !session_exists(&mut transaction, &key).await? {
            transaction.commit().await?;
            return Ok(false);
        }
        for statement in [
            "DELETE FROM subagent_assignments WHERE session_id = ?1",
            "DELETE FROM session_history_checkpoints WHERE logical_session_id = ?1",
            "DELETE FROM session_events WHERE logical_session_id = ?1",
            "DELETE FROM sessions WHERE logical_session_id = ?1",
        ] {
            toasty::sql::statement(statement)
                .bind(key.clone())
                .exec(&mut transaction)
                .await?;
        }
        transaction.commit().await?;
        self.changes.send_replace(());
        Ok(true)
    }

    pub async fn try_claim(&self, id: Uuid) -> anyhow::Result<Option<SessionLease>> {
        self.try_claim_inner(id, true).await
    }

    pub(crate) async fn try_claim_for_removal(
        &self,
        id: Uuid,
    ) -> anyhow::Result<Option<SessionLease>> {
        self.try_claim_inner(id, false).await
    }

    async fn try_claim_inner(
        &self,
        id: Uuid,
        reconcile: bool,
    ) -> anyhow::Result<Option<SessionLease>> {
        let root = self
            .data_dir
            .clone()
            .ok_or_else(|| anyhow!("ephemeral stores do not use file leases"))?;
        let owners = Arc::clone(&self.lease_owners);
        let lease =
            tokio::task::spawn_blocking(move || session_lease::try_claim(&root, id, owners))
                .await
                .map_err(|_| anyhow!("session lease task failed"))??;
        if reconcile && lease.is_some() {
            self.reconcile_claimed(id).await?;
        }
        Ok(lease)
    }

    pub async fn create(
        &self,
        logical_session_id: Uuid,
        cwd: &str,
    ) -> anyhow::Result<SessionEvent> {
        let _guard = self.writer.lock().await;
        let mut db = self.db.clone();
        let mut transaction = immediate_transaction(&mut db).await?;
        let created_at_ms = now_ms()?;
        let key = logical_session_id.to_string();
        orm::SessionRow::create()
            .logical_session_id(key.clone())
            .cwd(cwd.to_owned())
            .created_at_ms(created_at_ms)
            .parent_session_id(None::<String>)
            .fork_seq(None::<i64>)
            .title(None::<String>)
            .exec(&mut transaction)
            .await?;
        let event = SessionEvent {
            logical_session_id,
            seq: 1,
            event: Event::SessionCreated,
        };
        insert_event(&mut transaction, &key, &event).await?;
        transaction.commit().await?;
        Ok(event)
    }

    pub async fn append(
        &self,
        logical_session_id: Uuid,
        event: Event,
    ) -> anyhow::Result<SessionEvent> {
        let mut events = self.append_batch(logical_session_id, vec![event]).await?;
        events
            .pop()
            .ok_or_else(|| anyhow!("event batch did not return an event"))
    }

    pub async fn append_batch(
        &self,
        logical_session_id: Uuid,
        events: Vec<Event>,
    ) -> anyhow::Result<Vec<SessionEvent>> {
        ensure!(
            events
                .iter()
                .all(|event| !matches!(event, Event::SessionCreated)),
            "SessionCreated is only written by create"
        );
        let committed = writer::send_boundary(&self.writer_tx, logical_session_id, events)
            .await
            .map_err(|error| DriverError::history_write_failed(format!("{error:#}")))?;
        if self.data_dir.is_some()
            && committed.iter().any(|event| {
                matches!(
                    event.event,
                    Event::PromptFinished { .. }
                        | Event::PromptCancelled { .. }
                        | Event::PromptFailed { .. }
                )
            })
        {
            self.schedule_checkpoint(logical_session_id);
        }
        Ok(committed)
    }

    pub(super) fn schedule_checkpoint(&self, logical_session_id: Uuid) {
        if self.data_dir.is_none() {
            return;
        }
        let start = {
            let mut schedules = self
                .checkpoint_schedules
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let schedule = schedules.entry(logical_session_id).or_default();
            if schedule.running {
                schedule.pending = true;
                false
            } else {
                schedule.running = true;
                true
            }
        };
        if !start {
            return;
        }
        let store = self.clone();
        tokio::spawn(async move {
            loop {
                let _ = store.advance_checkpoint(logical_session_id).await;
                let rerun = {
                    let mut schedules = store
                        .checkpoint_schedules
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                    if schedules
                        .get_mut(&logical_session_id)
                        .is_some_and(|schedule| std::mem::take(&mut schedule.pending))
                    {
                        true
                    } else {
                        schedules.remove(&logical_session_id);
                        false
                    }
                };
                if !rerun {
                    break;
                }
            }
        });
    }

    pub(crate) fn writer_failure_watch(
        &self,
        logical_session_id: Uuid,
    ) -> tokio::sync::watch::Receiver<Option<String>> {
        self.write_shared.failure_watch(logical_session_id)
    }

    pub(crate) async fn writer_fatal_error(&self, logical_session_id: Uuid) -> Option<String> {
        self.write_shared.poison_error(logical_session_id).await
    }

    pub(crate) async fn enqueue_update(
        &self,
        logical_session_id: Uuid,
        event: Event,
    ) -> anyhow::Result<()> {
        writer::send_coalesced(
            &self.writer_tx,
            &self.write_shared,
            logical_session_id,
            event,
        )
        .await
        .map_err(|error| DriverError::history_write_failed(format!("{error:#}")))
    }

    pub async fn subscribe(
        &self,
        logical_session_id: Uuid,
        after_seq: i64,
    ) -> anyhow::Result<EventSubscription> {
        ensure!(after_seq >= 0, "subscription cursor must not be negative");
        let receiver = self
            .write_shared
            .broadcast_sender(logical_session_id)
            .subscribe();
        let head = self.head(logical_session_id).await?;
        ensure!(
            after_seq <= head,
            "subscription cursor is ahead of committed history"
        );
        let mut subscription =
            EventSubscription::new(self.clone(), logical_session_id, after_seq, receiver)?;
        subscription.fill_initial(head);
        Ok(subscription)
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

    pub async fn latest_binding(&self, logical_session_id: Uuid) -> anyhow::Result<StoredBinding> {
        let mut db = self.db.clone();
        let key = logical_session_id.to_string();
        let Some(session) = orm::SessionRow::filter_by_logical_session_id(&key)
            .first()
            .exec(&mut db)
            .await?
        else {
            bail!("unknown logical session");
        };
        let original_cwd = session.cwd;
        let binding = orm::SessionEventRow::filter(
            orm::SessionEventRow::fields()
                .logical_session_id()
                .eq(&key)
                .and(
                    orm::SessionEventRow::fields()
                        .kind()
                        .eq("harness_bound".to_string()),
                ),
        )
        .order_by(orm::SessionEventRow::fields().seq().desc())
        .first()
        .exec(&mut db)
        .await?;
        let Some(binding_row) = binding else {
            bail!("stored harness binding is missing");
        };
        let seq = binding_row.seq;
        let event: Event = serde_json::from_str(&binding_row.payload)
            .map_err(|_| anyhow!("stored harness binding is invalid"))?;
        let Event::HarnessBound {
            harness_id,
            native_session_id,
            cwd,
            ..
        } = event
        else {
            bail!("stored harness binding is invalid");
        };
        let cwd = match cwd {
            Some(cwd) => cwd,
            None if seq == 2 => original_cwd,
            None => bail!("stored harness binding has no workspace"),
        };
        ensure!(
            !harness_id.is_empty() && !native_session_id.is_empty(),
            "stored harness binding is invalid"
        );
        ensure!(
            absolute_wire_path(&cwd),
            "stored harness binding has no workspace"
        );
        Ok(StoredBinding {
            harness_id,
            native_session_id,
            cwd,
        })
    }

    pub async fn exists(&self, logical_session_id: Uuid) -> anyhow::Result<bool> {
        let mut db = self.db.clone();
        session_exists(&mut db, &logical_session_id.to_string()).await
    }

    pub async fn recent_sessions(&self) -> anyhow::Result<Vec<LocalSessionSummary>> {
        let mut db = self.db.clone();
        let rows = toasty::sql::query(include_str!("recent_sessions.sql"))
            .exec(&mut db)
            .await?;
        let mut sessions = Vec::new();
        for row in &rows {
            let field = |index: usize| row.as_record().and_then(|record| record.fields.get(index));
            let id = crate::db::value_as_string(
                field(0).ok_or_else(|| anyhow!("session row is missing its id"))?,
            )
            .ok_or_else(|| anyhow!("session id is not text"))?;
            let cwd = crate::db::value_as_string(
                field(1).ok_or_else(|| anyhow!("session row is missing its cwd"))?,
            )
            .ok_or_else(|| anyhow!("session cwd is not text"))?;
            let created_at_ms = crate::db::value_as_i64(
                field(2).ok_or_else(|| anyhow!("session row is missing its timestamp"))?,
            )
            .ok_or_else(|| anyhow!("session timestamp is not an integer"))?;
            let prompt_payload = field(3).and_then(crate::db::value_as_string);
            let binding_payload = field(4).and_then(crate::db::value_as_string);
            let title = prompt_payload.and_then(|payload| {
                serde_json::from_str::<Event>(&payload)
                    .ok()
                    .and_then(|event| match event {
                        Event::PromptSubmitted { text, .. } => {
                            let title = text.split('\n').next().unwrap_or("").trim();
                            (!title.is_empty()).then(|| title.chars().take(80).collect())
                        }
                        _ => None,
                    })
            });
            let harness = binding_payload.and_then(|payload| {
                serde_json::from_str::<Event>(&payload)
                    .ok()
                    .and_then(|event| match event {
                        Event::HarnessBound { harness_id, .. } => Some(harness_id),
                        _ => None,
                    })
            });
            sessions.push(LocalSessionSummary {
                id: Uuid::parse_str(&id)?,
                cwd,
                created_at_ms,
                title,
                harness,
            });
        }
        Ok(sessions)
    }

    pub async fn latest_session_for_cwd(&self, cwd: &str) -> anyhow::Result<Option<Uuid>> {
        let mut db = self.db.clone();
        let row = orm::SessionRow::filter(orm::SessionRow::fields().cwd().eq(cwd.to_owned()))
            .order_by((
                orm::SessionRow::fields().created_at_ms().desc(),
                orm::SessionRow::fields().logical_session_id().desc(),
            ))
            .first()
            .exec(&mut db)
            .await?;
        row.map(|row| Uuid::parse_str(&row.logical_session_id).map_err(Into::into))
            .transpose()
    }

    pub async fn head(&self, logical_session_id: Uuid) -> anyhow::Result<i64> {
        let mut db = self.db.clone();
        let key = logical_session_id.to_string();
        ensure!(
            session_exists(&mut db, &key).await?,
            "unknown logical session"
        );
        latest_seq(&mut db, &key).await
    }

    pub async fn replay(
        &self,
        logical_session_id: Uuid,
        after_seq: i64,
    ) -> anyhow::Result<Vec<SessionEvent>> {
        ensure!(after_seq >= 0, "replay cursor must not be negative");
        let mut db = self.db.clone();
        let key = logical_session_id.to_string();
        ensure!(
            session_exists(&mut db, &key).await?,
            "unknown logical session"
        );
        let rows = orm::SessionEventRow::filter(
            orm::SessionEventRow::fields()
                .logical_session_id()
                .eq(&key)
                .and(orm::SessionEventRow::fields().seq().gt(after_seq)),
        )
        .order_by(orm::SessionEventRow::fields().seq().asc())
        .limit(256)
        .exec(&mut db)
        .await?;
        let mut events = Vec::with_capacity(rows.len());
        for row in rows {
            let event: Event = serde_json::from_str(&row.payload)
                .map_err(|_| anyhow!("stored session event is invalid"))?;
            events.push(SessionEvent {
                logical_session_id,
                seq: row.seq,
                event,
            });
        }
        Ok(events)
    }
}

pub(super) fn now_ms() -> anyhow::Result<i64> {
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
    Ok(row.map(|row| row.seq).unwrap_or(0))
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
    transaction.commit().await?;
    Ok(committed)
}
