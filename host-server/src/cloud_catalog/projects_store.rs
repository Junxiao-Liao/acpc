use axum::http::StatusCode;
use uuid::Uuid;

use super::page::CatalogPage;
use super::records::{ProjectFileRecord, ProjectRecord};
use super::store::{CloudCatalog, ensure_project_exists, now_ms, optional_text, unavailable};
use crate::ApiError;

impl CloudCatalog {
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

    pub(super) async fn project_defaults(
        &self,
        owner: &str,
        project_id: Uuid,
    ) -> Result<(Option<String>, Option<String>), ApiError> {
        let connection = self.connection().await.map_err(|_| unavailable())?;
        let mut rows = connection
            .query(
                "SELECT d.default_harness, d.default_model FROM chat_projects p LEFT JOIN project_defaults d ON d.owner = p.owner AND d.project_id = p.id WHERE p.owner = ?1 AND p.id = ?2",
                turso::params![owner, project_id.to_string()],
            )
            .await
            .map_err(|_| unavailable())?;
        let Some(row) = rows.next().await.map_err(|_| unavailable())? else {
            return Err(ApiError(StatusCode::NOT_FOUND, "cloud project not found"));
        };
        Ok((optional_text(&row, 0)?, optional_text(&row, 1)?))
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
}
