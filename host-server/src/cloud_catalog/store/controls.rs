use uuid::Uuid;

use crate::ApiError;

use super::{CloudCatalog, now_ms, unavailable};

impl CloudCatalog {
    #[cfg(target_os = "linux")]
    pub(crate) async fn set_chat_effort(
        &self,
        owner: &str,
        chat: Uuid,
        effort: &str,
    ) -> Result<(), ApiError> {
        let _guard = self.writer.lock().await;
        let connection = self.connection().await.map_err(|_| unavailable())?;
        connection
            .execute(
                "INSERT INTO chat_control_preferences (owner, chat_id, effort) VALUES (?1, ?2, ?3)
                 ON CONFLICT(owner, chat_id) DO UPDATE SET effort = excluded.effort",
                turso::params![owner.to_owned(), chat.to_string(), effort.to_owned()],
            )
            .await
            .map_err(|_| unavailable())?;
        self.changes.send_replace(());
        Ok(())
    }

    #[cfg(target_os = "linux")]
    pub(crate) async fn effort_options(
        &self,
        harness: &str,
        model: &str,
    ) -> Result<Option<(String, Option<String>)>, ApiError> {
        let connection = self.connection().await.map_err(|_| unavailable())?;
        let mut rows = connection
            .query(
                "SELECT options, current_value FROM hosted_effort_options WHERE harness = ?1 AND model = ?2",
                turso::params![harness.to_owned(), model.to_owned()],
            )
            .await
            .map_err(|_| unavailable())?;
        let Some(row) = rows.next().await.map_err(|_| unavailable())? else {
            return Ok(None);
        };
        let options: String = row.get(0).map_err(|_| unavailable())?;
        let current: Option<String> = row.get(1).map_err(|_| unavailable())?;
        Ok(Some((options, current)))
    }

    #[cfg(target_os = "linux")]
    pub(crate) async fn save_effort_options(
        &self,
        harness: &str,
        model: &str,
        options: &str,
        current: Option<&str>,
    ) -> Result<(), ApiError> {
        let _guard = self.writer.lock().await;
        let connection = self.connection().await.map_err(|_| unavailable())?;
        connection
            .execute(
                "INSERT INTO hosted_effort_options (harness, model, options, current_value, updated_at_ms) VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(harness, model) DO UPDATE SET
                    options = excluded.options,
                    current_value = excluded.current_value,
                    updated_at_ms = excluded.updated_at_ms",
                turso::params![
                    harness.to_owned(),
                    model.to_owned(),
                    options.to_owned(),
                    match current {
                        Some(value) => turso::Value::Text(value.to_owned()),
                        None => turso::Value::Null,
                    },
                    now_ms()
                ],
            )
            .await
            .map_err(|_| unavailable())?;
        Ok(())
    }
}
