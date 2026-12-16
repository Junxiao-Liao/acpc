use std::collections::HashSet;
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
use super::path::prepare_database_path;
use super::session_lease::{self, SessionLease};

const SCHEMA: &str = include_str!("schema.sql");

#[derive(Clone)]
pub struct LocalEventStore {
    pub(super) database: turso::Database,
    pub(super) reader: Arc<Mutex<Option<turso::Connection>>>,
    pub(super) config_reader: Arc<Mutex<Option<turso::Connection>>>,
    pub(super) writer: Arc<Mutex<()>>,
    pub(super) changes: tokio::sync::watch::Sender<()>,
    pub(super) writer_tx: tokio::sync::mpsc::Sender<writer::Write>,
    pub(super) write_shared: Arc<WriteShared>,
    pub(super) lease_owners: Arc<StdMutex<HashSet<Uuid>>>,
    pub(super) history_cache_lock: Arc<Mutex<()>>,
    data_dir: Option<PathBuf>,
}

impl LocalEventStore {
    pub async fn open(data_dir: &Path) -> anyhow::Result<Self> {
        let dir = data_dir.to_path_buf();
        let (database_path, canonical) = tokio::task::spawn_blocking(move || {
            let database_path = prepare_database_path(&dir)?;
            let canonical = std::fs::canonicalize(&dir)?;
            Ok::<_, anyhow::Error>((database_path, canonical))
        })
        .await
        .map_err(|_| anyhow!("database path preparation failed"))??;
        let path_text = database_path
            .to_str()
            .ok_or_else(|| anyhow!("local database path is not valid UTF-8"))?;
        let database = match turso::Builder::new_local(path_text)
            .experimental_multiprocess_wal(true)
            .build()
            .await
        {
            Ok(database) => database,
            Err(error)
                if error
                    .to_string()
                    .contains("experimental multiprocess WAL is not supported") =>
            {
                turso::Builder::new_local(path_text).build().await?
            }
            Err(error) => return Err(error.into()),
        };
        let store = Self::from_database(database, Some(canonical));
        store.initialize().await?;
        Ok(store)
    }

    pub async fn open_ephemeral() -> anyhow::Result<Self> {
        let database = turso::Builder::new_local(":memory:").build().await?;
        let store = Self::from_database(database, None);
        store.initialize().await?;
        Ok(store)
    }

    fn from_database(database: turso::Database, data_dir: Option<PathBuf>) -> Self {
        let (changes, _) = tokio::sync::watch::channel(());
        let writer = Arc::new(Mutex::new(()));
        let write_shared = Arc::new(WriteShared::new());
        let writer_tx = writer::spawn_writer(
            database.clone(),
            Arc::clone(&writer),
            Arc::clone(&write_shared),
            changes.clone(),
        );
        Self {
            database,
            reader: Arc::new(Mutex::new(None)),
            config_reader: Arc::new(Mutex::new(None)),
            writer,
            changes,
            writer_tx,
            write_shared,
            lease_owners: Arc::new(StdMutex::new(HashSet::new())),
            history_cache_lock: Arc::new(Mutex::new(())),
            data_dir,
        }
    }

    async fn initialize(&self) -> anyhow::Result<()> {
        let connection = self.connection().await?;
        connection.execute_batch(SCHEMA).await?;
        ensure_harnesses_default_model_column(&connection).await?;
        connection
            .execute(
                "INSERT OR IGNORE INTO local_settings (id, tier_mode) VALUES (1, 'solo')",
                (),
            )
            .await?;
        Ok(())
    }

    pub(super) async fn connection(&self) -> anyhow::Result<turso::Connection> {
        let connection = self.database.connect()?;
        connection.busy_timeout(Duration::from_secs(5))?;
        connection.execute_batch("PRAGMA foreign_keys = ON").await?;
        Ok(connection)
    }

    pub(super) async fn read_connection(
        &self,
    ) -> anyhow::Result<tokio::sync::MutexGuard<'_, Option<turso::Connection>>> {
        let mut guard = self.reader.lock().await;
        if guard.is_none() {
            *guard = Some(self.connection().await?);
        }
        Ok(guard)
    }

    pub(super) async fn config_read_connection(
        &self,
    ) -> anyhow::Result<tokio::sync::MutexGuard<'_, Option<turso::Connection>>> {
        let mut guard = self.config_reader.lock().await;
        if guard.is_none() {
            *guard = Some(self.connection().await?);
        }
        Ok(guard)
    }

    pub fn data_dir(&self) -> Option<&Path> {
        self.data_dir.as_deref()
    }

    pub fn watch(&self) -> tokio::sync::watch::Receiver<()> {
        self.changes.subscribe()
    }

    pub async fn try_claim(&self, id: Uuid) -> anyhow::Result<Option<SessionLease>> {
        let root = self
            .data_dir
            .clone()
            .ok_or_else(|| anyhow!("ephemeral stores do not use file leases"))?;
        let owners = Arc::clone(&self.lease_owners);
        tokio::task::spawn_blocking(move || session_lease::try_claim(&root, id, owners))
            .await
            .map_err(|_| anyhow!("session lease task failed"))?
    }

    pub async fn create(
        &self,
        logical_session_id: Uuid,
        cwd: &str,
    ) -> anyhow::Result<SessionEvent> {
        let _guard = self.writer.lock().await;
        let connection = self.connection().await?;
        let cwd = cwd.to_owned();
        let event = create_session_tx(connection, logical_session_id, cwd).await?;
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
        let committed = writer::send_boundary(&self.writer_tx, logical_session_id, events).await?;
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
            let store = self.clone();
            tokio::spawn(async move {
                let _ = store.advance_checkpoint(logical_session_id).await;
            });
        }
        Ok(committed)
    }

    pub(crate) fn writer_failure_watch(
        &self,
        logical_session_id: Uuid,
    ) -> tokio::sync::watch::Receiver<Option<String>> {
        self.write_shared.failure_watch(logical_session_id)
    }

    pub(crate) async fn enqueue_text(
        &self,
        logical_session_id: Uuid,
        event: Event,
    ) -> anyhow::Result<()> {
        writer::send_text(
            &self.writer_tx,
            &self.write_shared,
            logical_session_id,
            event,
        )
        .await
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
        let guard = self.read_connection().await?;
        let connection = guard
            .as_ref()
            .ok_or_else(|| anyhow!("database connection unavailable"))?;
        let key = logical_session_id.to_string();
        let mut session_rows = connection
            .query(
                "SELECT cwd FROM sessions WHERE logical_session_id = ?1",
                turso::params![key.clone()],
            )
            .await?;
        let Some(session_row) = session_rows.next().await? else {
            bail!("unknown logical session");
        };
        let original_cwd: String = session_row.get(0)?;
        drop(session_rows);
        let mut binding_rows = connection
            .query(
                "SELECT seq, payload FROM session_events WHERE logical_session_id = ?1 AND kind = 'harness_bound' ORDER BY seq DESC LIMIT 1",
                turso::params![key],
            )
            .await?;
        let Some(binding_row) = binding_rows.next().await? else {
            bail!("stored harness binding is missing");
        };
        let seq: i64 = binding_row.get(0)?;
        let payload: String = binding_row.get(1)?;
        drop(binding_rows);
        let event: Event = serde_json::from_str(&payload)
            .map_err(|_| anyhow!("stored harness binding is invalid"))?;
        let Event::HarnessBound {
            harness_id,
            native_session_id,
            cwd,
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
        let guard = self.read_connection().await?;
        let connection = guard
            .as_ref()
            .ok_or_else(|| anyhow!("database connection unavailable"))?;
        let key = logical_session_id.to_string();
        session_exists(connection, &key).await
    }

    pub async fn recent_sessions(&self) -> anyhow::Result<Vec<LocalSessionSummary>> {
        let guard = self.read_connection().await?;
        let connection = guard
            .as_ref()
            .ok_or_else(|| anyhow!("database connection unavailable"))?;
        let mut rows = connection
            .query(include_str!("recent_sessions.sql"), ())
            .await?;
        let mut sessions = Vec::new();
        while let Some(row) = rows.next().await? {
            let id: String = row.get(0)?;
            let cwd: String = row.get(1)?;
            let created_at_ms: i64 = row.get(2)?;
            let prompt_payload: Option<String> = row.get(3)?;
            let binding_payload: Option<String> = row.get(4)?;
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
        let guard = self.read_connection().await?;
        let connection = guard
            .as_ref()
            .ok_or_else(|| anyhow!("database connection unavailable"))?;
        let mut rows = connection
            .query(
                "SELECT logical_session_id FROM sessions WHERE cwd = ?1 ORDER BY created_at_ms DESC, logical_session_id DESC LIMIT 1",
                turso::params![cwd.to_owned()],
            )
            .await?;
        let Some(row) = rows.next().await? else {
            return Ok(None);
        };
        let id: String = row.get(0)?;
        Ok(Some(Uuid::parse_str(&id)?))
    }

    pub async fn head(&self, logical_session_id: Uuid) -> anyhow::Result<i64> {
        let guard = self.read_connection().await?;
        let connection = guard
            .as_ref()
            .ok_or_else(|| anyhow!("database connection unavailable"))?;
        let key = logical_session_id.to_string();
        ensure!(
            session_exists(connection, &key).await?,
            "unknown logical session"
        );
        let mut rows = connection
            .query(
                "SELECT seq FROM session_events WHERE logical_session_id = ?1 ORDER BY seq DESC LIMIT 1",
                turso::params![key],
            )
            .await?;
        let Some(row) = rows.next().await? else {
            return Ok(0);
        };
        row.get(0).map_err(Into::into)
    }

    pub async fn replay(
        &self,
        logical_session_id: Uuid,
        after_seq: i64,
    ) -> anyhow::Result<Vec<SessionEvent>> {
        ensure!(after_seq >= 0, "replay cursor must not be negative");
        let guard = self.read_connection().await?;
        let connection = guard
            .as_ref()
            .ok_or_else(|| anyhow!("database connection unavailable"))?;
        let key = logical_session_id.to_string();
        ensure!(
            session_exists(connection, &key).await?,
            "unknown logical session"
        );
        let mut rows = connection
            .query(
                "SELECT seq, payload FROM session_events WHERE logical_session_id = ?1 AND seq > ?2 ORDER BY seq LIMIT 256",
                turso::params![key, after_seq],
            )
            .await?;
        let mut events = Vec::new();
        while let Some(row) = rows.next().await? {
            let seq: i64 = row.get(0)?;
            let payload: String = row.get(1)?;
            let event: Event = serde_json::from_str(&payload)
                .map_err(|_| anyhow!("stored session event is invalid"))?;
            events.push(SessionEvent {
                logical_session_id,
                seq,
                event,
            });
        }
        Ok(events)
    }
}

async fn ensure_harnesses_default_model_column(
    connection: &turso::Connection,
) -> anyhow::Result<()> {
    let mut rows = connection.query("PRAGMA table_info(harnesses)", ()).await?;
    let mut has_column = false;
    while let Some(row) = rows.next().await? {
        let name: String = row.get(1)?;
        if name == "default_model" {
            has_column = true;
            break;
        }
    }
    drop(rows);
    if !has_column {
        connection
            .execute("ALTER TABLE harnesses ADD COLUMN default_model TEXT", ())
            .await?;
    }
    Ok(())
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
        Event::ElicitationRequested { .. } => "elicitation_requested",
        Event::ElicitationResolved { .. } => "elicitation_resolved",
    }
}

pub(super) async fn insert_event(
    connection: &turso::Connection,
    key: &str,
    event: &SessionEvent,
) -> anyhow::Result<()> {
    let payload = serde_json::to_string(&event.event)
        .map_err(|_| anyhow!("failed to encode session event"))?;
    let kind = event_kind(&event.event);
    connection
        .execute(
            "INSERT INTO session_events (logical_session_id, seq, kind, payload) VALUES (?1, ?2, ?3, ?4)",
            turso::params![key.to_owned(), event.seq, kind.to_owned(), payload],
        )
        .await?;
    Ok(())
}

pub(super) async fn session_exists(
    connection: &turso::Connection,
    key: &str,
) -> anyhow::Result<bool> {
    let mut rows = connection
        .query(
            "SELECT 1 FROM sessions WHERE logical_session_id = ?1",
            turso::params![key.to_owned()],
        )
        .await?;
    Ok(rows.next().await?.is_some())
}

fn create_session_tx(
    mut connection: turso::Connection,
    logical_session_id: Uuid,
    cwd: String,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = anyhow::Result<SessionEvent>> + Send>> {
    Box::pin(async move {
        connection.set_transaction_behavior(turso::transaction::TransactionBehavior::Immediate);
        let transaction = connection.transaction().await?;
        let created_at_ms = now_ms()?;
        let key = logical_session_id.to_string();
        transaction
            .execute(
                "INSERT INTO sessions (logical_session_id, cwd, created_at_ms) VALUES (?1, ?2, ?3)",
                turso::params![key.clone(), cwd, created_at_ms],
            )
            .await?;
        let event = SessionEvent {
            logical_session_id,
            seq: 1,
            event: Event::SessionCreated,
        };
        insert_event(&transaction, &key, &event).await?;
        transaction.commit().await?;
        Ok(event)
    })
}

pub(super) async fn append_batch_tx(
    connection: &mut turso::Connection,
    logical_session_id: Uuid,
    events: Vec<Event>,
) -> anyhow::Result<Vec<SessionEvent>> {
    connection.set_transaction_behavior(turso::transaction::TransactionBehavior::Immediate);
    let transaction = connection.transaction().await?;
    let key = logical_session_id.to_string();
    ensure!(
        session_exists(&transaction, &key).await?,
        "unknown logical session"
    );
    let mut rows = transaction
        .query(
            "SELECT seq FROM session_events WHERE logical_session_id = ?1 ORDER BY seq DESC LIMIT 1",
            turso::params![key.clone()],
        )
        .await?;
    let mut last_seq: i64 = match rows.next().await? {
        Some(row) => row.get(0)?,
        None => 0,
    };
    drop(rows);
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
        insert_event(&transaction, &key, &event).await?;
        committed.push(event);
    }
    transaction.commit().await?;
    Ok(committed)
}
