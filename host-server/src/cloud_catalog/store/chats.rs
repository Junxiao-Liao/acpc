use axum::http::StatusCode;
use uuid::Uuid;

use super::writer::{CatalogWrite, CatalogWriter, RecordWrite};
use super::{
    CloudCatalog, delete_chat_rows, ensure_project_exists, immediate_transaction, int_field,
    now_ms, optional_text, text_field, unavailable,
};
use crate::ApiError;
use crate::cloud_catalog::orm;
use crate::cloud_catalog::page::CatalogPage;
use crate::cloud_catalog::records::ChatRecord;
use crate::cloud_catalog::strings::{CHAT_CREATION_REQUEST_CONFLICT, CHAT_NOT_FOUND};

impl CloudCatalog {
    pub(crate) async fn chat_exists(&self, owner: &str, chat: Uuid) -> Result<(), ApiError> {
        let mut db = self.db();
        let rows = toasty::sql::query("SELECT 1 FROM chats WHERE owner = ?1 AND id = ?2")
            .bind(owner.to_owned())
            .bind(chat.to_string())
            .exec(&mut db)
            .await
            .map_err(|_| unavailable())?;
        if rows.is_empty() {
            return Err(ApiError(StatusCode::NOT_FOUND, CHAT_NOT_FOUND));
        }
        Ok(())
    }

    pub(crate) async fn create_chat(
        &self,
        owner: String,
        requested_id: Option<Uuid>,
        project_id: Option<Uuid>,
        title: String,
    ) -> Result<ChatRecord, ApiError> {
        self.write(|reply| {
            CatalogWrite::Record(RecordWrite::CreateChat {
                owner,
                requested_id,
                project_id,
                title,
                reply,
            })
        })
        .await
    }

    pub(crate) async fn delete_chat(&self, owner: String, chat: Uuid) -> Result<(), ApiError> {
        self.write(|reply| CatalogWrite::Record(RecordWrite::DeleteChat { owner, chat, reply }))
            .await
    }

    pub(crate) async fn list_chats(
        &self,
        owner: String,
        page: CatalogPage,
    ) -> Result<Vec<ChatRecord>, ApiError> {
        let mut db = self.db();
        let rows = match page.project_id {
            Some(project) => toasty::sql::query(
                "SELECT id, project_id, title, created_at_ms FROM chats WHERE owner = ?1 AND project_id = ?5 AND created_at_ms <= ?2 AND (created_at_ms < ?2 OR id < ?3) ORDER BY created_at_ms DESC, id DESC LIMIT ?4",
            )
            .bind(owner)
            .bind(page.created_at_ms)
            .bind(page.id)
            .bind(page.limit)
            .bind(project.to_string())
            .exec(&mut db)
            .await
            .map_err(|_| unavailable())?,
            None => toasty::sql::query(
                "SELECT id, project_id, title, created_at_ms FROM chats WHERE owner = ?1 AND created_at_ms <= ?2 AND (created_at_ms < ?2 OR id < ?3) ORDER BY created_at_ms DESC, id DESC LIMIT ?4",
            )
            .bind(owner)
            .bind(page.created_at_ms)
            .bind(page.id)
            .bind(page.limit)
            .exec(&mut db)
            .await
            .map_err(|_| unavailable())?,
        };
        let mut chats = Vec::new();
        for row in &rows {
            let id = text_field(row, 0)?;
            let project = optional_text(row, 1)?;
            chats.push(ChatRecord {
                id: Uuid::parse_str(&id).map_err(|_| unavailable())?,
                project_id: project
                    .map(|value| Uuid::parse_str(&value).map_err(|_| unavailable()))
                    .transpose()?,
                title: text_field(row, 2)?,
                created_at_ms: int_field(row, 3)?,
            });
        }
        Ok(chats)
    }
}

impl CatalogWriter {
    pub(in crate::cloud_catalog) async fn create_chat(
        &self,
        owner: String,
        requested_id: Option<Uuid>,
        project_id: Option<Uuid>,
        title: String,
    ) -> Result<ChatRecord, ApiError> {
        let mut db = self.db();
        let mut transaction = immediate_transaction(&mut db).await?;
        let project_text = project_id.map(|id| id.to_string());
        if let Some(project) = &project_text {
            ensure_project_exists(&mut transaction, &owner, project).await?;
        }
        if let Some(requested) = requested_id {
            let rows = toasty::sql::query(
                "SELECT c.id, c.project_id, c.title, c.created_at_ms FROM chat_creation_requests r JOIN chats c ON c.owner = r.owner AND c.id = r.chat_id WHERE r.owner = ?1 AND r.request_id = ?2",
            )
            .bind(owner.clone())
            .bind(requested.to_string())
            .exec(&mut transaction)
            .await
            .map_err(|_| unavailable())?;
            if let Some(row) = rows.first() {
                let id = text_field(row, 0)?;
                let existing_project = optional_text(row, 1)?;
                let existing_title = text_field(row, 2)?;
                if existing_project != project_text || existing_title != title {
                    return Err(ApiError(
                        StatusCode::CONFLICT,
                        CHAT_CREATION_REQUEST_CONFLICT,
                    ));
                }
                let record = ChatRecord {
                    id: Uuid::parse_str(&id).map_err(|_| unavailable())?,
                    project_id: existing_project
                        .map(|value| Uuid::parse_str(&value).map_err(|_| unavailable()))
                        .transpose()?,
                    title: existing_title,
                    created_at_ms: int_field(row, 3)?,
                };
                transaction.commit().await.map_err(|_| unavailable())?;
                return Ok(record);
            }
        }
        let record = ChatRecord {
            id: Uuid::new_v4(),
            project_id,
            title,
            created_at_ms: now_ms(),
        };
        orm::ChatRow::create()
            .owner(owner.clone())
            .id(record.id.to_string())
            .project_id(project_text)
            .title(record.title.clone())
            .created_at_ms(record.created_at_ms)
            .exec(&mut transaction)
            .await
            .map_err(|_| unavailable())?;
        if let Some(requested) = requested_id {
            orm::ChatCreationRequestRow::create()
                .owner(owner.clone())
                .request_id(requested.to_string())
                .chat_id(record.id.to_string())
                .exec(&mut transaction)
                .await
                .map_err(|_| unavailable())?;
        }
        transaction.commit().await.map_err(|_| unavailable())?;
        self.notices.notify_catalog(&owner);
        Ok(record)
    }

    pub(in crate::cloud_catalog) async fn delete_chat(
        &self,
        owner: String,
        chat: Uuid,
    ) -> Result<(), ApiError> {
        let mut db = self.db();
        let mut transaction = immediate_transaction(&mut db).await?;
        let chat_key = chat.to_string();
        let rows = toasty::sql::query("SELECT 1 FROM chats WHERE owner = ?1 AND id = ?2")
            .bind(owner.clone())
            .bind(chat_key.clone())
            .exec(&mut transaction)
            .await
            .map_err(|_| unavailable())?;
        if rows.is_empty() {
            return Err(ApiError(StatusCode::NOT_FOUND, CHAT_NOT_FOUND));
        }
        delete_chat_rows(&mut transaction, &owner, &chat_key).await?;
        let deleted = toasty::sql::statement("DELETE FROM chats WHERE owner = ?1 AND id = ?2")
            .bind(owner.clone())
            .bind(chat_key)
            .exec(&mut transaction)
            .await
            .map_err(|_| unavailable())?;
        if deleted != 1 {
            return Err(unavailable());
        }
        transaction.commit().await.map_err(|_| unavailable())?;
        self.notices.notify_owner(&owner);
        Ok(())
    }
}
