use std::path::Path;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use axum::http::StatusCode;
use tokio::sync::Mutex;
use uuid::Uuid;

use super::records::{ChatRecord, ProjectRecord};
use crate::ApiError;

#[derive(Clone)]
pub(super) struct CloudCatalog {
    database: turso::Database,
    writer: Arc<Mutex<()>>,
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
    };
    let connection = catalog.connection().await?;
    connection
        .execute_batch(include_str!("../cloud_catalog.sql"))
        .await?;
    Ok(catalog)
}

impl CloudCatalog {
    async fn connection(&self) -> anyhow::Result<turso::Connection> {
        let connection = self.database.connect()?;
        connection.execute_batch("PRAGMA foreign_keys = ON").await?;
        Ok(connection)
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
                    owner,
                    record.id.to_string(),
                    record.title.clone(),
                    record.instructions.clone(),
                    record.created_at_ms
                ],
            )
            .await
            .map_err(|_| unavailable())?;
        Ok(record)
    }

    pub(super) async fn list_projects(
        &self,
        owner: String,
    ) -> Result<Vec<ProjectRecord>, ApiError> {
        let connection = self.connection().await.map_err(|_| unavailable())?;
        let mut rows = connection
            .query(
                "SELECT id, title, instructions, created_at_ms FROM chat_projects WHERE owner = ?1 ORDER BY created_at_ms DESC, id DESC LIMIT 100",
                turso::params![owner],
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
                    owner,
                    record.id.to_string(),
                    project_text,
                    record.title.clone(),
                    record.created_at_ms
                ],
            )
            .await
            .map_err(|_| unavailable())?;
        Ok(record)
    }

    pub(super) async fn list_chats(&self, owner: String) -> Result<Vec<ChatRecord>, ApiError> {
        let connection = self.connection().await.map_err(|_| unavailable())?;
        let mut rows = connection
            .query(
                "SELECT id, project_id, title, created_at_ms FROM chats WHERE owner = ?1 ORDER BY created_at_ms DESC, id DESC LIMIT 100",
                turso::params![owner],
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
