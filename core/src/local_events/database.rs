use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use acpc_protocol::events::{Event, SessionEvent};
use acpc_protocol::local_sessions::LocalSessionSummary;
use acpc_protocol::session_path::absolute_wire_path;
use anyhow::{Context, anyhow, bail, ensure};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use uuid::Uuid;

use super::binding::StoredBinding;
use super::path::prepare_database_path;
use super::session_lease::{self, SessionLease};

const SCHEMA: &str = include_str!("schema.sql");

#[derive(Clone)]
pub struct LocalEventStore {
    connection: Arc<Mutex<Connection>>,
    changes: tokio::sync::watch::Sender<()>,
    data_dir: Option<std::path::PathBuf>,
}

impl LocalEventStore {
    pub async fn open(data_dir: &Path) -> anyhow::Result<Self> {
        let data_dir = data_dir.to_path_buf();
        blocking(move || open_store(&data_dir)).await
    }

    pub async fn open_ephemeral() -> anyhow::Result<Self> {
        blocking(|| {
            let connection = Connection::open_in_memory()?;
            connection.execute_batch(
                "PRAGMA foreign_keys = ON; PRAGMA temp_store = MEMORY; PRAGMA max_page_count = 2048;",
            )?;
            connection.execute_batch(SCHEMA)?;
            Ok(Self::from_connection(connection, None))
        })
        .await
    }

    fn from_connection(connection: Connection, data_dir: Option<std::path::PathBuf>) -> Self {
        let (changes, _) = tokio::sync::watch::channel(());
        Self {
            connection: Arc::new(Mutex::new(connection)),
            changes,
            data_dir,
        }
    }

    pub fn watch(&self) -> tokio::sync::watch::Receiver<()> {
        self.changes.subscribe()
    }

    pub async fn try_claim(&self, id: Uuid) -> anyhow::Result<Option<SessionLease>> {
        let root = self
            .data_dir
            .clone()
            .ok_or_else(|| anyhow!("ephemeral stores do not use file leases"))?;
        blocking(move || session_lease::try_claim(&root, id)).await
    }

    pub async fn create(
        &self,
        logical_session_id: Uuid,
        cwd: &str,
    ) -> anyhow::Result<SessionEvent> {
        let connection = Arc::clone(&self.connection);
        let changes = self.changes.clone();
        let cwd = cwd.to_owned();
        blocking(move || {
            let mut connection = lock_connection(&connection)?;
            let created_at_ms =
                i64::try_from(SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis())?;
            let key = logical_session_id.to_string();
            let transaction =
                connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            transaction.execute(
                "INSERT INTO sessions (logical_session_id, cwd, created_at_ms) VALUES (?1, ?2, ?3)",
                params![&key, cwd, created_at_ms],
            )?;
            let event = SessionEvent {
                logical_session_id,
                seq: 1,
                event: Event::SessionCreated,
            };
            insert_event(&transaction, &key, &event)?;
            transaction.commit()?;
            changes.send_replace(());
            Ok(event)
        })
        .await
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
        let connection = Arc::clone(&self.connection);
        let changes = self.changes.clone();
        let notify = !events.is_empty();
        blocking(move || {
            let mut connection = lock_connection(&connection)?;
            let key = logical_session_id.to_string();
            let transaction =
                connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            ensure!(
                session_exists(&transaction, &key)?,
                "unknown logical session"
            );
            let last: Option<i64> = transaction
                .query_row(
                    "SELECT seq FROM session_events WHERE logical_session_id = ?1 ORDER BY seq DESC LIMIT 1",
                    params![&key],
                    |row| row.get(0),
                )
                .optional()?;
            let mut last_seq = last.unwrap_or(0);
            let mut committed = Vec::new();
            for event in events {
                last_seq = last_seq
                    .checked_add(1)
                    .ok_or_else(|| anyhow!("session event sequence overflow"))?;
                let event = SessionEvent {
                    logical_session_id,
                    seq: last_seq,
                    event,
                };
                insert_event(&transaction, &key, &event)?;
                committed.push(event);
            }
            transaction.commit()?;
            if notify {
                changes.send_replace(());
            }
            Ok(committed)
        })
        .await
    }

    pub async fn latest_binding(&self, logical_session_id: Uuid) -> anyhow::Result<StoredBinding> {
        let connection = Arc::clone(&self.connection);
        blocking(move || {
            let mut connection = lock_connection(&connection)?;
            let key = logical_session_id.to_string();
            let transaction =
                connection.transaction_with_behavior(TransactionBehavior::Deferred)?;
            let original_cwd: Option<String> = transaction
                .query_row(
                    "SELECT cwd FROM sessions WHERE logical_session_id = ?1",
                    params![&key],
                    |row| row.get(0),
                )
                .optional()?;
            let Some(original_cwd) = original_cwd else {
                bail!("unknown logical session");
            };
            let binding = transaction
                .query_row(
                    "SELECT seq, payload FROM session_events WHERE logical_session_id = ?1 AND json_extract(payload, '$.kind') = 'harness_bound' ORDER BY seq DESC LIMIT 1",
                    params![&key],
                    |row| Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?)),
                )
                .optional()?;
            drop(transaction);
            let Some((seq, payload)) = binding else {
                bail!("stored harness binding is missing");
            };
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
        })
        .await
    }

    pub async fn exists(&self, logical_session_id: Uuid) -> anyhow::Result<bool> {
        let connection = Arc::clone(&self.connection);
        blocking(move || {
            let connection = lock_connection(&connection)?;
            let key = logical_session_id.to_string();
            Ok(session_exists(&connection, &key)?)
        })
        .await
    }

    pub async fn recent_sessions(&self) -> anyhow::Result<Vec<LocalSessionSummary>> {
        let connection = Arc::clone(&self.connection);
        blocking(move || {
            let connection = lock_connection(&connection)?;
            let mut statement = connection.prepare(include_str!("recent_sessions.sql"))?;
            let rows = statement.query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, i64>(2)?,
                ))
            })?;
            let mut sessions = Vec::new();
            for row in rows {
                let (id, cwd, created_at_ms) = row?;
                sessions.push(LocalSessionSummary {
                    id: Uuid::parse_str(&id)?,
                    cwd,
                    created_at_ms,
                });
            }
            Ok(sessions)
        })
        .await
    }

    pub async fn replay(
        &self,
        logical_session_id: Uuid,
        after_seq: i64,
    ) -> anyhow::Result<Vec<SessionEvent>> {
        ensure!(after_seq >= 0, "replay cursor must not be negative");
        let connection = Arc::clone(&self.connection);
        blocking(move || {
            let connection = lock_connection(&connection)?;
            let key = logical_session_id.to_string();
            ensure!(
                session_exists(&connection, &key)?,
                "unknown logical session"
            );
            let mut statement = connection.prepare(
                "SELECT seq, payload FROM session_events WHERE logical_session_id = ?1 AND seq > ?2 ORDER BY seq LIMIT 256",
            )?;
            let rows = statement.query_map(params![&key, after_seq], |row| {
                Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
            })?;
            let mut events = Vec::new();
            for row in rows {
                let (seq, payload) = row?;
                let event: Event = serde_json::from_str(&payload)
                    .map_err(|_| anyhow!("stored session event is invalid"))?;
                events.push(SessionEvent {
                    logical_session_id,
                    seq,
                    event,
                });
            }
            Ok(events)
        })
        .await
    }
}

async fn blocking<T>(
    operation: impl FnOnce() -> anyhow::Result<T> + Send + 'static,
) -> anyhow::Result<T>
where
    T: Send + 'static,
{
    tokio::task::spawn_blocking(operation)
        .await
        .map_err(|_| anyhow!("local event store task failed"))?
}

fn lock_connection(
    connection: &Arc<Mutex<Connection>>,
) -> anyhow::Result<std::sync::MutexGuard<'_, Connection>> {
    connection
        .lock()
        .map_err(|_| anyhow!("local event store lock poisoned"))
}

fn insert_event(
    transaction: &rusqlite::Transaction<'_>,
    key: &str,
    event: &SessionEvent,
) -> anyhow::Result<()> {
    let payload = serde_json::to_string(&event.event)
        .map_err(|_| anyhow!("failed to encode session event"))?;
    transaction.execute(
        "INSERT INTO session_events (logical_session_id, seq, payload) VALUES (?1, ?2, ?3)",
        params![key, event.seq, payload],
    )?;
    Ok(())
}

fn session_exists(connection: &Connection, key: &str) -> rusqlite::Result<bool> {
    Ok(connection
        .query_row(
            "SELECT 1 FROM sessions WHERE logical_session_id = ?1",
            params![key],
            |_| Ok(()),
        )
        .optional()?
        .is_some())
}

fn open_store(data_dir: &Path) -> anyhow::Result<LocalEventStore> {
    let database_path = prepare_database_path(data_dir)?;
    let mut connection = Connection::open(&database_path).with_context(|| {
        format!(
            "failed to open local event database {}",
            database_path.display()
        )
    })?;
    connection
        .busy_timeout(Duration::from_secs(5))
        .context("failed to configure local event database")?;
    connection
        .execute_batch("PRAGMA foreign_keys = ON; PRAGMA synchronous = NORMAL;")
        .context("failed to configure local event database")?;
    let journal_mode: String = connection
        .query_row("PRAGMA journal_mode", [], |row| row.get(0))
        .context("failed to read local event journal mode")?;
    if !journal_mode.eq_ignore_ascii_case("wal") {
        let journal_mode: String = connection
            .query_row("PRAGMA journal_mode = WAL", [], |row| row.get(0))
            .context("failed to enable local event WAL mode")?;
        ensure!(
            journal_mode.eq_ignore_ascii_case("wal"),
            "local event database did not enter WAL mode"
        );
    }
    let user_version: i64 = connection
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .context("failed to read local event schema version")?;
    match user_version {
        0 => {
            let transaction = connection
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .context("failed to start local event migration")?;
            let migration_version: i64 = transaction
                .query_row("PRAGMA user_version", [], |row| row.get(0))
                .context("failed to read local event schema version")?;
            match migration_version {
                0 => transaction
                    .execute_batch(SCHEMA)
                    .context("failed to migrate local event database")?,
                1 => {}
                _ => bail!("unknown local event schema version"),
            }
            transaction
                .commit()
                .context("failed to commit local event migration")?;
        }
        1 => {}
        _ => bail!("unknown local event schema version"),
    }
    let data_dir = std::fs::canonicalize(data_dir)?;
    Ok(LocalEventStore::from_connection(connection, Some(data_dir)))
}
