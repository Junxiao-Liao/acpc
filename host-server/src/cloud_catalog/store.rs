use std::path::Path;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use acpc_protocol::events::{Event, SessionEvent};
use axum::http::StatusCode;
use tokio::sync::{Mutex, watch};
use uuid::Uuid;

use super::changes::CatalogChanges;
use super::page::CatalogPage;
use super::records::{ChatRecord, ProjectFileRecord, ProjectRecord, ResearchEvidenceRecord};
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
    connection
        .execute_batch(include_str!("0002_project_extensions.sql"))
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
    ) -> Result<(String, Vec<(String, String)>, Vec<SessionEvent>), ApiError> {
        let connection = catalog_connection(self.database)
            .await
            .map_err(|_| unavailable())?;
        let chat_key = chat.to_string();
        let (instructions, project_id) =
            chat_project_context(&connection, owner.clone(), chat_key.clone()).await?;
        let notes = match project_id {
            Some(project_id) => load_project_notes(&connection, owner.clone(), project_id).await?,
            None => Vec::new(),
        };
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
        Ok((instructions, notes, history))
    }

    pub(super) async fn commit_turn(
        self,
        owner: String,
        chat: Uuid,
        expected_seq: i64,
        events: Vec<Event>,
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

    pub(super) async fn switch_chat_harness(
        self,
        owner: String,
        chat: Uuid,
        harness: String,
        model: Option<String>,
    ) -> Result<Vec<SessionEvent>, ApiError> {
        let _guard = self.writer.lock_owned().await;
        let changes = self.changes.clone();
        let connection = catalog_connection(self.database)
            .await
            .map_err(|_| unavailable())?;
        let chat_key = chat.to_string();
        chat_instructions(&connection, owner.clone(), chat_key.clone()).await?;
        let previous: String = connection
            .query(
                "SELECT active_harness FROM chat_settings WHERE owner = ?1 AND chat_id = ?2",
                turso::params![owner.clone(), chat_key.clone()],
            )
            .await
            .map_err(|_| unavailable())?
            .next()
            .await
            .map_err(|_| unavailable())?
            .and_then(|row| row.get::<String>(0).ok())
            .unwrap_or_else(|| "hosted".to_owned());
        connection
            .execute(
                "INSERT INTO chat_settings (owner, chat_id, active_harness, active_model) VALUES (?1, ?2, ?3, ?4) ON CONFLICT(owner, chat_id) DO UPDATE SET active_harness = excluded.active_harness, active_model = excluded.active_model",
                turso::params![owner.clone(), chat_key.clone(), harness.clone(), model],
            )
            .await
            .map_err(|_| unavailable())?;
        let current_seq: i64 = connection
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
        let events = vec![
            Event::HandoffCompiled {
                from_harness: previous,
                to_harness: harness.clone(),
                summarized: false,
            },
            Event::HarnessBound {
                harness_id: harness,
                native_session_id: format!("cloud-{}", Uuid::new_v4()),
                cwd: Some("/workspace".to_owned()),
            },
        ];
        let committed = commit_events(connection, owner, chat, current_seq, events).await?;
        changes.send_replace(());
        Ok(committed)
    }

    pub(super) async fn create_project(
        &self,
        owner: String,
        title: String,
        instructions: String,
        default_harness: Option<String>,
        default_model: Option<String>,
    ) -> Result<ProjectRecord, ApiError> {
        let _guard = self.writer.lock().await;
        let connection = self.connection().await.map_err(|_| unavailable())?;
        let record = ProjectRecord {
            id: Uuid::new_v4(),
            title,
            instructions,
            created_at_ms: now_ms(),
            default_harness: default_harness.clone(),
            default_model: default_model.clone(),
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
        if default_harness.is_some() || default_model.is_some() {
            connection
                .execute(
                    "INSERT INTO project_defaults (owner, project_id, default_harness, default_model) VALUES (?1, ?2, ?3, ?4)",
                    turso::params![
                        owner.clone(),
                        record.id.to_string(),
                        default_harness,
                        default_model
                    ],
                )
                .await
                .map_err(|_| unavailable())?;
        }
        self.catalog_changes.notify(&owner);
        Ok(record)
    }

    pub(super) async fn update_project(
        &self,
        owner: String,
        project_id: Uuid,
        instructions: Option<String>,
        default_harness: Option<Option<String>>,
        default_model: Option<Option<String>>,
    ) -> Result<ProjectRecord, ApiError> {
        let _guard = self.writer.lock().await;
        let connection = self.connection().await.map_err(|_| unavailable())?;
        let project_key = project_id.to_string();
        let mut rows = connection
            .query(
                "SELECT p.title, p.instructions, p.created_at_ms, d.default_harness, d.default_model FROM chat_projects p LEFT JOIN project_defaults d ON d.owner = p.owner AND d.project_id = p.id WHERE p.owner = ?1 AND p.id = ?2",
                turso::params![owner.clone(), project_key.clone()],
            )
            .await
            .map_err(|_| unavailable())?;
        let Some(row) = rows.next().await.map_err(|_| unavailable())? else {
            return Err(ApiError(StatusCode::NOT_FOUND, "cloud project not found"));
        };
        let title: String = row.get(0).map_err(|_| unavailable())?;
        let current_instructions: String = row.get(1).map_err(|_| unavailable())?;
        let created_at_ms: i64 = row.get(2).map_err(|_| unavailable())?;
        let current_harness = optional_text(&row, 3)?;
        let current_model = optional_text(&row, 4)?;
        let next_instructions = instructions.unwrap_or(current_instructions);
        let next_harness = default_harness.unwrap_or(current_harness);
        let next_model = default_model.unwrap_or(current_model);
        connection
            .execute(
                "UPDATE chat_projects SET instructions = ?3 WHERE owner = ?1 AND id = ?2",
                turso::params![
                    owner.clone(),
                    project_key.clone(),
                    next_instructions.clone()
                ],
            )
            .await
            .map_err(|_| unavailable())?;
        connection
            .execute(
                "INSERT INTO project_defaults (owner, project_id, default_harness, default_model) VALUES (?1, ?2, ?3, ?4) ON CONFLICT(owner, project_id) DO UPDATE SET default_harness = excluded.default_harness, default_model = excluded.default_model",
                turso::params![
                    owner.clone(),
                    project_key,
                    next_harness.clone(),
                    next_model.clone()
                ],
            )
            .await
            .map_err(|_| unavailable())?;
        self.catalog_changes.notify(&owner);
        Ok(ProjectRecord {
            id: project_id,
            title,
            instructions: next_instructions,
            created_at_ms,
            default_harness: next_harness,
            default_model: next_model,
        })
    }

    pub(super) async fn list_projects(
        &self,
        owner: String,
        page: CatalogPage,
    ) -> Result<Vec<ProjectRecord>, ApiError> {
        let connection = self.connection().await.map_err(|_| unavailable())?;
        let mut rows = connection
            .query(
                "SELECT p.id, p.title, p.instructions, p.created_at_ms, d.default_harness, d.default_model FROM chat_projects p LEFT JOIN project_defaults d ON d.owner = p.owner AND d.project_id = p.id WHERE p.owner = ?1 AND p.created_at_ms <= ?2 AND (p.created_at_ms < ?2 OR p.id < ?3) ORDER BY p.created_at_ms DESC, p.id DESC LIMIT ?4",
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
                default_harness: optional_text(&row, 4)?,
                default_model: optional_text(&row, 5)?,
            });
        }
        Ok(projects)
    }

    pub(super) async fn add_project_file(
        &self,
        owner: String,
        project_id: Uuid,
        name: String,
        content: String,
    ) -> Result<ProjectFileRecord, ApiError> {
        let _guard = self.writer.lock().await;
        let connection = self.connection().await.map_err(|_| unavailable())?;
        let project_key = project_id.to_string();
        ensure_project_exists(&connection, &owner, &project_key).await?;
        let record = ProjectFileRecord {
            id: Uuid::new_v4(),
            project_id,
            name,
            content,
            created_at_ms: now_ms(),
        };
        connection
            .execute(
                "INSERT INTO project_files (owner, project_id, id, name, content, created_at_ms) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                turso::params![
                    owner.clone(),
                    project_key,
                    record.id.to_string(),
                    record.name.clone(),
                    record.content.clone(),
                    record.created_at_ms
                ],
            )
            .await
            .map_err(|_| unavailable())?;
        self.catalog_changes.notify(&owner);
        Ok(record)
    }

    pub(super) async fn list_project_files(
        &self,
        owner: String,
        project_id: Uuid,
    ) -> Result<Vec<ProjectFileRecord>, ApiError> {
        let connection = self.connection().await.map_err(|_| unavailable())?;
        let project_key = project_id.to_string();
        ensure_project_exists(&connection, &owner, &project_key).await?;
        let mut rows = connection
            .query(
                "SELECT id, name, content, created_at_ms FROM project_files WHERE owner = ?1 AND project_id = ?2 ORDER BY created_at_ms DESC, id DESC LIMIT 32",
                turso::params![owner, project_key],
            )
            .await
            .map_err(|_| unavailable())?;
        let mut files = Vec::new();
        while let Some(row) = rows.next().await.map_err(|_| unavailable())? {
            let id: String = row.get(0).map_err(|_| unavailable())?;
            files.push(ProjectFileRecord {
                id: Uuid::parse_str(&id).map_err(|_| unavailable())?,
                project_id,
                name: row.get(1).map_err(|_| unavailable())?,
                content: row.get(2).map_err(|_| unavailable())?,
                created_at_ms: row.get(3).map_err(|_| unavailable())?,
            });
        }
        Ok(files)
    }

    pub(super) async fn delete_project_file(
        &self,
        owner: String,
        project_id: Uuid,
        file_id: Uuid,
    ) -> Result<(), ApiError> {
        let _guard = self.writer.lock().await;
        let connection = self.connection().await.map_err(|_| unavailable())?;
        let affected = connection
            .execute(
                "DELETE FROM project_files WHERE owner = ?1 AND project_id = ?2 AND id = ?3",
                turso::params![owner.clone(), project_id.to_string(), file_id.to_string()],
            )
            .await
            .map_err(|_| unavailable())?;
        if affected == 0 {
            return Err(ApiError(StatusCode::NOT_FOUND, "project file not found"));
        }
        self.catalog_changes.notify(&owner);
        Ok(())
    }

    pub(super) async fn record_research_evidence(
        &self,
        owner: String,
        chat_id: Uuid,
        depth: String,
        topic: String,
        summary: String,
    ) -> Result<ResearchEvidenceRecord, ApiError> {
        let _guard = self.writer.lock().await;
        let connection = self.connection().await.map_err(|_| unavailable())?;
        let chat_key = chat_id.to_string();
        chat_instructions(&connection, owner.clone(), chat_key.clone()).await?;
        let record = ResearchEvidenceRecord {
            id: Uuid::new_v4(),
            chat_id,
            depth,
            topic,
            summary,
            created_at_ms: now_ms(),
        };
        connection
            .execute(
                "INSERT INTO chat_research_evidence (owner, chat_id, id, depth, topic, summary, created_at_ms) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                turso::params![
                    owner,
                    chat_key,
                    record.id.to_string(),
                    record.depth.clone(),
                    record.topic.clone(),
                    record.summary.clone(),
                    record.created_at_ms
                ],
            )
            .await
            .map_err(|_| unavailable())?;
        Ok(record)
    }

    pub(super) async fn list_research_evidence(
        &self,
        owner: String,
        chat_id: Uuid,
    ) -> Result<Vec<ResearchEvidenceRecord>, ApiError> {
        let connection = self.connection().await.map_err(|_| unavailable())?;
        let chat_key = chat_id.to_string();
        chat_instructions(&connection, owner.clone(), chat_key.clone()).await?;
        let mut rows = connection
            .query(
                "SELECT id, depth, topic, summary, created_at_ms FROM chat_research_evidence WHERE owner = ?1 AND chat_id = ?2 ORDER BY created_at_ms DESC, id DESC LIMIT 32",
                turso::params![owner, chat_key],
            )
            .await
            .map_err(|_| unavailable())?;
        let mut items = Vec::new();
        while let Some(row) = rows.next().await.map_err(|_| unavailable())? {
            let id: String = row.get(0).map_err(|_| unavailable())?;
            items.push(ResearchEvidenceRecord {
                id: Uuid::parse_str(&id).map_err(|_| unavailable())?,
                chat_id,
                depth: row.get(1).map_err(|_| unavailable())?,
                topic: row.get(2).map_err(|_| unavailable())?,
                summary: row.get(3).map_err(|_| unavailable())?,
                created_at_ms: row.get(4).map_err(|_| unavailable())?,
            });
        }
        Ok(items)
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
            ensure_project_exists(&connection, &owner, project).await?;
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
            let project = optional_text(&row, 1)?;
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

fn commit_events(
    mut connection: turso::Connection,
    owner: String,
    chat: Uuid,
    expected_seq: i64,
    events: Vec<Event>,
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

async fn ensure_project_exists(
    connection: &turso::Connection,
    owner: &str,
    project_key: &str,
) -> Result<(), ApiError> {
    let mut rows = connection
        .query(
            "SELECT 1 FROM chat_projects WHERE owner = ?1 AND id = ?2",
            turso::params![owner.to_owned(), project_key.to_owned()],
        )
        .await
        .map_err(|_| unavailable())?;
    if rows.next().await.map_err(|_| unavailable())?.is_none() {
        return Err(ApiError(StatusCode::NOT_FOUND, "cloud project not found"));
    }
    Ok(())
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
    let (instructions, _) = chat_project_context(connection, owner, chat).await?;
    Ok(instructions)
}

async fn chat_project_context(
    connection: &turso::Connection,
    owner: String,
    chat: String,
) -> Result<(String, Option<String>), ApiError> {
    let mut rows = connection
        .query(
            "SELECT COALESCE(p.instructions, ''), c.project_id FROM chats c LEFT JOIN chat_projects p ON p.owner = c.owner AND p.id = c.project_id WHERE c.owner = ?1 AND c.id = ?2".to_owned(),
            turso::params![owner, chat],
        )
        .await
        .map_err(|_| unavailable())?;
    let row = rows
        .next()
        .await
        .map_err(|_| unavailable())?
        .ok_or(ApiError(StatusCode::NOT_FOUND, "cloud chat not found"))?;
    let instructions: String = row.get(0).map_err(|_| unavailable())?;
    let project_id = optional_text(&row, 1)?;
    Ok((instructions, project_id))
}

#[cfg(target_os = "linux")]
async fn load_project_notes(
    connection: &turso::Connection,
    owner: String,
    project_id: String,
) -> Result<Vec<(String, String)>, ApiError> {
    let mut rows = connection
        .query(
            "SELECT name, content FROM project_files WHERE owner = ?1 AND project_id = ?2 ORDER BY created_at_ms DESC, id DESC LIMIT 8".to_owned(),
            turso::params![owner, project_id],
        )
        .await
        .map_err(|_| unavailable())?;
    let mut notes = Vec::new();
    while let Some(row) = rows.next().await.map_err(|_| unavailable())? {
        let name: String = row.get(0).map_err(|_| unavailable())?;
        let content: String = row.get(1).map_err(|_| unavailable())?;
        notes.push((name, content));
    }
    Ok(notes)
}

fn optional_text(row: &turso::Row, index: usize) -> Result<Option<String>, ApiError> {
    match row.get_value(index).map_err(|_| unavailable())? {
        turso::Value::Null => Ok(None),
        turso::Value::Text(value) => Ok(Some(value)),
        _ => Err(unavailable()),
    }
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
