use axum::http::StatusCode;
use uuid::Uuid;

use super::orm;
use super::page::CatalogPage;
use super::records::{ProjectFileEntry, ProjectFileRecord, ProjectRecord};
use super::store::writer::{CatalogWrite, CatalogWriter, RecordWrite};
use super::store::{
    CloudCatalog, delete_chat_rows, ensure_project_exists, immediate_transaction, int_field,
    now_ms, optional_text, text_field, unavailable,
};
use super::strings::{PROJECT_FILE_NOT_FOUND, PROJECT_NOT_FOUND};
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
        self.write(|reply| {
            CatalogWrite::Record(RecordWrite::CreateProject {
                owner,
                title,
                instructions,
                default_harness,
                default_model,
                reply,
            })
        })
        .await
    }

    pub(super) async fn project_defaults(
        &self,
        owner: &str,
        project_id: Uuid,
    ) -> Result<(Option<String>, Option<String>), ApiError> {
        let mut db = self.db();
        let rows = toasty::sql::query(
            "SELECT d.default_harness, d.default_model FROM chat_projects p LEFT JOIN project_defaults d ON d.owner = p.owner AND d.project_id = p.id WHERE p.owner = ?1 AND p.id = ?2",
        )
        .bind(owner.to_owned())
        .bind(project_id.to_string())
        .exec(&mut db)
        .await
        .map_err(|_| unavailable())?;
        let Some(row) = rows.first() else {
            return Err(ApiError(StatusCode::NOT_FOUND, PROJECT_NOT_FOUND));
        };
        Ok((optional_text(row, 0)?, optional_text(row, 1)?))
    }

    pub(super) async fn project_chat_ids(
        &self,
        owner: &str,
        project_id: Uuid,
    ) -> Result<Vec<Uuid>, ApiError> {
        let mut db = self.db();
        let project_key = project_id.to_string();
        ensure_project_exists(&mut db, owner, &project_key).await?;
        let rows = toasty::sql::query(
            "SELECT id FROM chats WHERE owner = ?1 AND project_id = ?2 ORDER BY created_at_ms ASC, id ASC",
        )
        .bind(owner.to_owned())
        .bind(project_key)
        .exec(&mut db)
        .await
        .map_err(|_| unavailable())?;
        let mut chats = Vec::with_capacity(rows.len());
        for row in &rows {
            let id = text_field(row, 0)?;
            chats.push(Uuid::parse_str(&id).map_err(|_| unavailable())?);
        }
        Ok(chats)
    }

    pub(super) async fn delete_project(
        &self,
        owner: String,
        project_id: Uuid,
    ) -> Result<(), ApiError> {
        self.write(|reply| {
            CatalogWrite::Record(RecordWrite::DeleteProject {
                owner,
                project_id,
                reply,
            })
        })
        .await
    }

    pub(super) async fn update_project(
        &self,
        owner: String,
        project_id: Uuid,
        instructions: Option<String>,
        default_harness: Option<Option<String>>,
        default_model: Option<Option<String>>,
    ) -> Result<ProjectRecord, ApiError> {
        self.write(|reply| {
            CatalogWrite::Record(RecordWrite::UpdateProject {
                owner,
                project_id,
                instructions,
                default_harness,
                default_model,
                reply,
            })
        })
        .await
    }

    pub(super) async fn list_projects(
        &self,
        owner: String,
        page: CatalogPage,
    ) -> Result<Vec<ProjectRecord>, ApiError> {
        let mut db = self.db();
        let rows = toasty::sql::query(
            "SELECT p.id, p.title, p.instructions, p.created_at_ms, d.default_harness, d.default_model FROM chat_projects p LEFT JOIN project_defaults d ON d.owner = p.owner AND d.project_id = p.id WHERE p.owner = ?1 AND p.created_at_ms <= ?2 AND (p.created_at_ms < ?2 OR p.id < ?3) ORDER BY p.created_at_ms DESC, p.id DESC LIMIT ?4",
        )
        .bind(owner)
        .bind(page.created_at_ms)
        .bind(page.id)
        .bind(page.limit)
        .exec(&mut db)
        .await
        .map_err(|_| unavailable())?;
        let mut projects = Vec::new();
        for row in &rows {
            let id = text_field(row, 0)?;
            projects.push(ProjectRecord {
                id: Uuid::parse_str(&id).map_err(|_| unavailable())?,
                title: text_field(row, 1)?,
                instructions: text_field(row, 2)?,
                created_at_ms: int_field(row, 3)?,
                default_harness: optional_text(row, 4)?,
                default_model: optional_text(row, 5)?,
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
        self.write(|reply| {
            CatalogWrite::Record(RecordWrite::AddProjectFile {
                owner,
                project_id,
                name,
                content,
                reply,
            })
        })
        .await
    }

    pub(super) async fn list_project_files(
        &self,
        owner: String,
        project_id: Uuid,
    ) -> Result<Vec<ProjectFileEntry>, ApiError> {
        let mut db = self.db();
        let project_key = project_id.to_string();
        ensure_project_exists(&mut db, &owner, &project_key).await?;
        let rows = toasty::sql::query(
            "SELECT id, name, created_at_ms FROM project_files WHERE owner = ?1 AND project_id = ?2 ORDER BY created_at_ms DESC, id DESC",
        )
        .bind(owner)
        .bind(project_key)
        .exec(&mut db)
        .await
        .map_err(|_| unavailable())?;
        rows.iter()
            .map(|row| {
                Ok(ProjectFileEntry {
                    id: Uuid::parse_str(&text_field(row, 0)?).map_err(|_| unavailable())?,
                    project_id,
                    name: text_field(row, 1)?,
                    created_at_ms: int_field(row, 2)?,
                })
            })
            .collect()
    }

    pub(super) async fn project_file(
        &self,
        owner: String,
        project_id: Uuid,
        file_id: Uuid,
    ) -> Result<ProjectFileRecord, ApiError> {
        let fields = orm::ProjectFileRow::fields();
        let row = orm::ProjectFileRow::filter(
            fields
                .owner()
                .eq(owner)
                .and(fields.project_id().eq(project_id.to_string()))
                .and(fields.id().eq(file_id.to_string())),
        )
        .first()
        .exec(&mut self.db())
        .await
        .map_err(|_| unavailable())?
        .ok_or(ApiError(StatusCode::NOT_FOUND, PROJECT_FILE_NOT_FOUND))?;
        Ok(ProjectFileRecord {
            id: file_id,
            project_id,
            name: row.name,
            content: row.content,
            created_at_ms: row.created_at_ms,
        })
    }

    pub(super) async fn delete_project_file(
        &self,
        owner: String,
        project_id: Uuid,
        file_id: Uuid,
    ) -> Result<(), ApiError> {
        self.write(|reply| {
            CatalogWrite::Record(RecordWrite::DeleteProjectFile {
                owner,
                project_id,
                file_id,
                reply,
            })
        })
        .await
    }
}

impl CatalogWriter {
    pub(in crate::cloud_catalog) async fn create_project(
        &self,
        owner: String,
        title: String,
        instructions: String,
        default_harness: Option<String>,
        default_model: Option<String>,
    ) -> Result<ProjectRecord, ApiError> {
        let mut db = self.db();
        let record = ProjectRecord {
            id: Uuid::new_v4(),
            title,
            instructions,
            created_at_ms: now_ms(),
            default_harness: default_harness.clone(),
            default_model: default_model.clone(),
        };
        orm::ChatProjectRow::create()
            .owner(owner.clone())
            .id(record.id.to_string())
            .title(record.title.clone())
            .instructions(record.instructions.clone())
            .created_at_ms(record.created_at_ms)
            .exec(&mut db)
            .await
            .map_err(|_| unavailable())?;
        if default_harness.is_some() || default_model.is_some() {
            orm::ProjectDefaultRow::create()
                .owner(owner.clone())
                .project_id(record.id.to_string())
                .default_harness(default_harness)
                .default_model(default_model)
                .exec(&mut db)
                .await
                .map_err(|_| unavailable())?;
        }
        self.notices.notify_catalog(&owner);
        Ok(record)
    }

    pub(in crate::cloud_catalog) async fn delete_project(
        &self,
        owner: String,
        project_id: Uuid,
    ) -> Result<(), ApiError> {
        let mut db = self.db();
        let mut transaction = immediate_transaction(&mut db).await?;
        let project_key = project_id.to_string();
        ensure_project_exists(&mut transaction, &owner, &project_key).await?;
        let rows = toasty::sql::query(
            "SELECT id FROM chats WHERE owner = ?1 AND project_id = ?2 ORDER BY created_at_ms ASC, id ASC",
        )
        .bind(owner.clone())
        .bind(project_key.clone())
        .exec(&mut transaction)
        .await
        .map_err(|_| unavailable())?;
        let mut chat_keys = Vec::with_capacity(rows.len());
        for row in &rows {
            chat_keys.push(text_field(row, 0)?);
        }
        for chat_key in &chat_keys {
            delete_chat_rows(&mut transaction, &owner, chat_key).await?;
        }
        let deleted_chats =
            toasty::sql::statement("DELETE FROM chats WHERE owner = ?1 AND project_id = ?2")
                .bind(owner.clone())
                .bind(project_key.clone())
                .exec(&mut transaction)
                .await
                .map_err(|_| unavailable())?;
        if deleted_chats != chat_keys.len() as u64 {
            return Err(unavailable());
        }
        for statement in [
            "DELETE FROM project_files WHERE owner = ?1 AND project_id = ?2",
            "DELETE FROM project_defaults WHERE owner = ?1 AND project_id = ?2",
            "DELETE FROM chat_projects WHERE owner = ?1 AND id = ?2",
        ] {
            toasty::sql::statement(statement)
                .bind(owner.clone())
                .bind(project_key.clone())
                .exec(&mut transaction)
                .await
                .map_err(|_| unavailable())?;
        }
        transaction.commit().await.map_err(|_| unavailable())?;
        self.notices.notify_owner(&owner);
        Ok(())
    }

    pub(in crate::cloud_catalog) async fn update_project(
        &self,
        owner: String,
        project_id: Uuid,
        instructions: Option<String>,
        default_harness: Option<Option<String>>,
        default_model: Option<Option<String>>,
    ) -> Result<ProjectRecord, ApiError> {
        let mut db = self.db();
        let project_key = project_id.to_string();
        let rows = toasty::sql::query(
            "SELECT p.title, p.instructions, p.created_at_ms, d.default_harness, d.default_model FROM chat_projects p LEFT JOIN project_defaults d ON d.owner = p.owner AND d.project_id = p.id WHERE p.owner = ?1 AND p.id = ?2",
        )
        .bind(owner.clone())
        .bind(project_key.clone())
        .exec(&mut db)
        .await
        .map_err(|_| unavailable())?;
        let Some(row) = rows.first() else {
            return Err(ApiError(StatusCode::NOT_FOUND, PROJECT_NOT_FOUND));
        };
        let title = text_field(row, 0)?;
        let current_instructions = text_field(row, 1)?;
        let created_at_ms = int_field(row, 2)?;
        let current_harness = optional_text(row, 3)?;
        let current_model = optional_text(row, 4)?;
        let next_instructions = instructions.unwrap_or(current_instructions);
        let next_harness = default_harness.unwrap_or(current_harness);
        let next_model = default_model.unwrap_or(current_model);
        orm::ChatProjectRow::filter(
            orm::ChatProjectRow::fields()
                .owner()
                .eq(owner.clone())
                .and(orm::ChatProjectRow::fields().id().eq(project_key.clone())),
        )
        .update()
        .instructions(next_instructions.clone())
        .exec(&mut db)
        .await
        .map_err(|_| unavailable())?;
        orm::ProjectDefaultRow::upsert_by_owner_and_project_id(owner.clone(), project_key)
            .default_harness(next_harness.clone())
            .default_model(next_model.clone())
            .exec(&mut db)
            .await
            .map_err(|_| unavailable())?;
        self.notices.notify_catalog(&owner);
        Ok(ProjectRecord {
            id: project_id,
            title,
            instructions: next_instructions,
            created_at_ms,
            default_harness: next_harness,
            default_model: next_model,
        })
    }

    pub(in crate::cloud_catalog) async fn add_project_file(
        &self,
        owner: String,
        project_id: Uuid,
        name: String,
        content: String,
    ) -> Result<ProjectFileRecord, ApiError> {
        let mut db = self.db();
        let project_key = project_id.to_string();
        ensure_project_exists(&mut db, &owner, &project_key).await?;
        let record = ProjectFileRecord {
            id: Uuid::new_v4(),
            project_id,
            name,
            content,
            created_at_ms: now_ms(),
        };
        orm::ProjectFileRow::create()
            .owner(owner.clone())
            .project_id(project_key)
            .id(record.id.to_string())
            .name(record.name.clone())
            .content(record.content.clone())
            .created_at_ms(record.created_at_ms)
            .exec(&mut db)
            .await
            .map_err(|_| unavailable())?;
        self.notices.notify_catalog(&owner);
        Ok(record)
    }

    pub(in crate::cloud_catalog) async fn delete_project_file(
        &self,
        owner: String,
        project_id: Uuid,
        file_id: Uuid,
    ) -> Result<(), ApiError> {
        let mut db = self.db();
        let affected = orm::ProjectFileRow::filter(
            orm::ProjectFileRow::fields()
                .owner()
                .eq(owner.clone())
                .and(
                    orm::ProjectFileRow::fields()
                        .project_id()
                        .eq(project_id.to_string()),
                )
                .and(orm::ProjectFileRow::fields().id().eq(file_id.to_string())),
        )
        .delete()
        .affected_count()
        .exec(&mut db)
        .await
        .map_err(|_| unavailable())?;
        if affected == 0 {
            return Err(ApiError(StatusCode::NOT_FOUND, PROJECT_FILE_NOT_FOUND));
        }
        self.notices.notify_catalog(&owner);
        Ok(())
    }
}
