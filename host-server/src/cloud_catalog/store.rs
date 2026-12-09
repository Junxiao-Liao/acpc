use std::path::Path;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

#[cfg(target_os = "linux")]
use acpc_protocol::events::Event;
use acpc_protocol::events::SessionEvent;
use axum::http::StatusCode;
use tokio::sync::{Mutex, watch};
use uuid::Uuid;

use super::changes::CatalogChanges;
use super::page::CatalogPage;
use super::records::{ChatRecord, ProjectRecord};
use crate::ApiError;

#[derive(Clone)]
pub(super) struct CloudCatalog {
    database: turso::Database,
    writer: Arc<Mutex<()>>,
    changes: watch::Sender<()>,
    catalog_changes: CatalogChanges,
}

pub(super) async fn open(path: &Path) -> anyhow::Result<CloudCatalog> {
    super::path::validate(path)?;
    let text = path
        .to_str()
        .ok_or_else(|| anyhow::anyhow!("invalid cloud catalog path"))?;
    let database = turso::Builder::new_local(text).build().await?;
    let catalog = CloudCatalog {
        database,
        writer: Arc::new(Mutex::new(())),
        changes: watch::channel(()).0,
        catalog_changes: CatalogChanges::default(),
    };
    let connection = catalog.connection().await?;
    connection
        .execute_batch(include_str!("../cloud_catalog.sql"))
        .await?;
    connection
        .execute_batch(include_str!("0001_chat_events.sql"))
        .await?;
    Ok(catalog)
}

impl CloudCatalog {
    pub(super) fn watch(&self) -> watch::Receiver<()> {
        self.changes.subscribe()
    }

    pub(super) fn watch_catalog(&self, owner: &str) -> watch::Receiver<()> {
        self.catalog_changes.watch(owner)
    }

    async fn connection(&self) -> anyhow::Result<turso::Connection> {
        let connection = self.database.connect()?;
        connection.execute_batch("PRAGMA foreign_keys = ON").await?;
        Ok(connection)
    }

    pub(super) async fn replay(
        &self,
        owner: &str,
        chat: Uuid,
        after_seq: i64,
    ) -> Result<Vec<SessionEvent>, ApiError> {
        let connection = self.connection().await.map_err(|_| unavailable())?;
        let chat_key = chat.to_string();
        chat_instructions(&connection, owner.to_owned(), chat_key.clone()).await?;
        read_events(
            connection,
            chat,
            "SELECT seq, payload FROM chat_events WHERE owner = ?1 AND chat_id = ?2 AND seq > ?3 ORDER BY seq LIMIT 96",
            turso::params![owner.to_owned(), chat_key, after_seq],
        )
        .await
    }

    #[cfg(target_os = "linux")]
    pub(super) async fn turn_context(
        self,
        owner: String,
        chat: Uuid,
        expected_seq: i64,
    ) -> Result<(String, Vec<SessionEvent>), ApiError> {
        let connection = catalog_connection(self.database)
            .await
            .map_err(|_| unavailable())?;
        let chat_key = chat.to_string();
        let instructions =
            chat_instructions(&connection, owner.to_owned(), chat_key.clone()).await?;
        let mut history = read_events(
            connection,
            chat,
            "SELECT seq, payload FROM chat_events WHERE owner = ?1 AND chat_id = ?2 ORDER BY seq DESC LIMIT 12",
            turso::params![owner, chat_key],
        )
        .await?;
        if history.first().map_or(0, |event| event.seq) != expected_seq {
            return Err(stale_cursor());
        }
        history.reverse();
        Ok((instructions, history))
    }

    #[cfg(target_os = "linux")]
    pub(super) async fn commit_turn(
        self,
        owner: String,
        chat: Uuid,
        expected_seq: i64,
        events: [Event; 3],
    ) -> Result<Vec<SessionEvent>, ApiError> {
        let _guard = self.writer.lock_owned().await;
        let changes = self.changes.clone();
        let connection = catalog_connection(self.database)
            .await
            .map_err(|_| unavailable())?;
        let committed = commit_events(connection, owner, chat, expected_seq, events).await?;
        changes.send_replace(());
        Ok(committed)
    }

    pub(super) async fn create_project(
        &self,
        owner: String,
        title: String,
        instructions: String,
    ) -> Result<ProjectRecord, ApiError> {
        let _guard = self.writer.lock().await;
        let connection = self.connection().await.map_err(|_| unavailable())?;
        let record = ProjectRecord {
            id: Uuid::new_v4(),
            title,
            instructions,
            created_at_ms: now_ms(),
        };
        connection
            .execute(
                "INSERT INTO chat_projects (owner, id, title, instructions, created_at_ms) VALUES (?1, ?2, ?3, ?4, ?5)",
                turso::params![
                    owner.clone(),
                    record.id.to_string(),
                    record.title.clone(),
                    record.instructions.clone(),
                    record.created_at_ms
                ],
            )
            .await
            .map_err(|_| unavailable())?;
        self.catalog_changes.notify(&owner);
        Ok(record)
    }

    pub(super) async fn list_projects(
        &self,
        owner: String,
        page: CatalogPage,
    ) -> Result<Vec<ProjectRecord>, ApiError> {
        let connection = self.connection().await.map_err(|_| unavailable())?;
        let mut rows = connection
            .query(
                "SELECT id, title, instructions, created_at_ms FROM chat_projects WHERE owner = ?1 AND created_at_ms <= ?2 AND (created_at_ms < ?2 OR id < ?3) ORDER BY created_at_ms DESC, id DESC LIMIT ?4",
                turso::params![owner, page.created_at_ms, page.id, page.limit],
            )
            .await
            .map_err(|_| unavailable())?;
        let mut projects = Vec::new();
        while let Some(row) = rows.next().await.map_err(|_| unavailable())? {
            let id: String = row.get(0).map_err(|_| unavailable())?;
            projects.push(ProjectRecord {
                id: Uuid::parse_str(&id).map_err(|_| unavailable())?,
                title: row.get(1).map_err(|_| unavailable())?,
                instructions: row.get(2).map_err(|_| unavailable())?,
                created_at_ms: row.get(3).map_err(|_| unavailable())?,
            });
        }
        Ok(projects)
    }

    pub(super) async fn create_chat(
        &self,
        owner: String,
        project_id: Option<Uuid>,
        title: String,
    ) -> Result<ChatRecord, ApiError> {
        let _guard = self.writer.lock().await;
        let connection = self.connection().await.map_err(|_| unavailable())?;
        let project_text = project_id.map(|id| id.to_string());
        if let Some(project) = &project_text {
            let mut rows = connection
                .query(
                    "SELECT 1 FROM chat_projects WHERE owner = ?1 AND id = ?2",
                    turso::params![owner.clone(), project.clone()],
                )
                .await
                .map_err(|_| unavailable())?;
            if rows.next().await.map_err(|_| unavailable())?.is_none() {
                return Err(ApiError(StatusCode::NOT_FOUND, "cloud project not found"));
            }
        }
        let record = ChatRecord {
            id: Uuid::new_v4(),
            project_id,
            title,
            created_at_ms: now_ms(),
        };
        connection
            .execute(
                "INSERT INTO chats (owner, id, project_id, title, created_at_ms) VALUES (?1, ?2, ?3, ?4, ?5)",
                turso::params![
                    owner.clone(),
                    record.id.to_string(),
                    project_text,
                    record.title.clone(),
                    record.created_at_ms
                ],
            )
            .await
            .map_err(|_| unavailable())?;
        self.catalog_changes.notify(&owner);
        Ok(record)
    }

    pub(super) async fn list_chats(
        &self,
        owner: String,
        page: CatalogPage,
    ) -> Result<Vec<ChatRecord>, ApiError> {
        let connection = self.connection().await.map_err(|_| unavailable())?;
        let mut rows = connection
            .query(
                "SELECT id, project_id, title, created_at_ms FROM chats WHERE owner = ?1 AND created_at_ms <= ?2 AND (created_at_ms < ?2 OR id < ?3) ORDER BY created_at_ms DESC, id DESC LIMIT ?4",
                turso::params![owner, page.created_at_ms, page.id, page.limit],
            )
            .await
            .map_err(|_| unavailable())?;
        let mut chats = Vec::new();
        while let Some(row) = rows.next().await.map_err(|_| unavailable())? {
            let id: String = row.get(0).map_err(|_| unavailable())?;
            let project = match row.get_value(1).map_err(|_| unavailable())? {
                turso::Value::Null => None,
                turso::Value::Text(value) => Some(value),
                _ => return Err(unavailable()),
            };
            chats.push(ChatRecord {
                id: Uuid::parse_str(&id).map_err(|_| unavailable())?,
                project_id: project
                    .map(|value| Uuid::parse_str(&value).map_err(|_| unavailable()))
                    .transpose()?,
                title: row.get(2).map_err(|_| unavailable())?,
                created_at_ms: row.get(3).map_err(|_| unavailable())?,
            });
        }
        Ok(chats)
    }
}

#[cfg(target_os = "linux")]
fn commit_events(
    mut connection: turso::Connection,
    owner: String,
    chat: Uuid,
    expected_seq: i64,
    events: [Event; 3],
) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<Vec<SessionEvent>, ApiError>> + Send>>
{
    Box::pin(async move {
        connection.set_transaction_behavior(turso::transaction::TransactionBehavior::Immediate);
        let transaction = connection.transaction().await.map_err(|_| unavailable())?;
        let chat_key = chat.to_string();
        chat_instructions(&transaction, owner.clone(), chat_key.clone()).await?;
        let current_seq: i64 = transaction
            .query(
                "SELECT COALESCE(MAX(seq), 0) FROM chat_events WHERE owner = ?1 AND chat_id = ?2",
                turso::params![owner.clone(), chat_key.clone()],
            )
            .await
            .map_err(|_| unavailable())?
            .next()
            .await
            .map_err(|_| unavailable())?
            .ok_or_else(unavailable)?
            .get(0)
            .map_err(|_| unavailable())?;
        if current_seq != expected_seq {
            return Err(stale_cursor());
        }
        let mut committed = Vec::with_capacity(events.len());
        for (offset, event) in (1..).zip(events) {
            let seq = current_seq.checked_add(offset).ok_or_else(unavailable)?;
            let payload = serde_json::to_string(&event).map_err(|_| unavailable())?;
            transaction
                .execute(
                    "INSERT INTO chat_events (owner, chat_id, seq, payload) VALUES (?1, ?2, ?3, ?4)",
                    turso::params![owner.clone(), chat_key.clone(), seq, payload],
                )
                .await
                .map_err(|_| unavailable())?;
            committed.push(SessionEvent {
                logical_session_id: chat,
                seq,
                event,
            });
        }
        transaction.commit().await.map_err(|_| unavailable())?;
        Ok(committed)
    })
}

async fn catalog_connection(database: turso::Database) -> anyhow::Result<turso::Connection> {
    let connection = database.connect()?;
    connection
        .execute_batch("PRAGMA foreign_keys = ON".to_owned())
        .await?;
    Ok(connection)
}

async fn chat_instructions(
    connection: &turso::Connection,
    owner: String,
    chat: String,
) -> Result<String, ApiError> {
    let mut rows = connection
        .query(
            "SELECT COALESCE(p.instructions, '') FROM chats c LEFT JOIN chat_projects p ON p.owner = c.owner AND p.id = c.project_id WHERE c.owner = ?1 AND c.id = ?2".to_owned(),
            turso::params![owner, chat],
        )
        .await
        .map_err(|_| unavailable())?;
    rows.next()
        .await
        .map_err(|_| unavailable())?
        .ok_or(ApiError(StatusCode::NOT_FOUND, "cloud chat not found"))?
        .get(0)
        .map_err(|_| unavailable())
}

async fn read_events(
    connection: turso::Connection,
    chat: Uuid,
    sql: &'static str,
    params: impl turso::IntoParams + Send + 'static,
) -> Result<Vec<SessionEvent>, ApiError> {
    let mut rows = connection
        .query(sql, params)
        .await
        .map_err(|_| unavailable())?;
    let mut events = Vec::new();
    while let Some(row) = rows.next().await.map_err(|_| unavailable())? {
        let payload: String = row.get(1).map_err(|_| unavailable())?;
        events.push(SessionEvent {
            logical_session_id: chat,
            seq: row.get(0).map_err(|_| unavailable())?,
            event: serde_json::from_str(&payload).map_err(|_| unavailable())?,
        });
    }
    Ok(events)
}

#[cfg(target_os = "linux")]
fn stale_cursor() -> ApiError {
    ApiError(StatusCode::CONFLICT, "cloud chat cursor changed")
}

fn unavailable() -> ApiError {
    ApiError(
        StatusCode::INTERNAL_SERVER_ERROR,
        "cloud catalog unavailable",
    )
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0)
}
