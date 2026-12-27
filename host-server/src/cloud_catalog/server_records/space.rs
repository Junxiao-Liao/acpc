use uuid::Uuid;

use super::ServerRecords;
use crate::ApiError;
use crate::cloud_catalog::store::{immediate_transaction, int_field, text_field, unavailable};

fn size_field(row: &toasty::stmt::Value, index: usize) -> Result<u64, ApiError> {
    u64::try_from(int_field(row, index)?).map_err(|_| unavailable())
}

impl ServerRecords {
    pub(crate) async fn setting(&self, name: &str) -> Result<Option<String>, ApiError> {
        let rows = toasty::sql::query("SELECT value FROM server_settings WHERE name = ?1")
            .bind(name.to_owned())
            .exec(&mut self.db())
            .await
            .map_err(|_| unavailable())?;
        rows.first().map(|row| text_field(row, 0)).transpose()
    }

    pub(crate) async fn save_settings(&self, settings: &[(&str, String)]) -> Result<(), ApiError> {
        let mut db = self.db();
        let mut transaction = immediate_transaction(&mut db).await?;
        for (name, value) in settings {
            toasty::sql::statement(
                "INSERT INTO server_settings (name, value) VALUES (?1, ?2)
                 ON CONFLICT (name) DO UPDATE SET value = excluded.value",
            )
            .bind((*name).to_owned())
            .bind(value.clone())
            .exec(&mut transaction)
            .await
            .map_err(|_| unavailable())?;
        }
        transaction.commit().await.map_err(|_| unavailable())
    }

    pub(crate) async fn owners_of_chats(&self) -> Result<Vec<(String, Uuid)>, ApiError> {
        let rows = toasty::sql::query("SELECT owner, id FROM chats")
            .exec(&mut self.db())
            .await
            .map_err(|_| unavailable())?;
        rows.iter()
            .map(|row| {
                let chat = Uuid::parse_str(&text_field(row, 1)?).map_err(|_| unavailable())?;
                Ok((text_field(row, 0)?, chat))
            })
            .collect()
    }

    pub(crate) async fn sizes_of_events(
        &self,
        owner: &str,
        chat: Uuid,
    ) -> Result<Vec<u64>, ApiError> {
        let rows = toasty::sql::query(
            "SELECT octet_length(payload) FROM chat_events WHERE owner = ?1 AND chat_id = ?2",
        )
        .bind(owner.to_owned())
        .bind(chat.to_string())
        .exec(&mut self.db())
        .await
        .map_err(|_| unavailable())?;
        rows.iter().map(|row| size_field(row, 0)).collect()
    }

    pub(crate) async fn sizes_of_project_files(&self) -> Result<Vec<(String, u64)>, ApiError> {
        let rows = toasty::sql::query("SELECT owner, octet_length(content) FROM project_files")
            .exec(&mut self.db())
            .await
            .map_err(|_| unavailable())?;
        rows.iter()
            .map(|row| Ok((text_field(row, 0)?, size_field(row, 1)?)))
            .collect()
    }
}
