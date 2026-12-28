use serde::Serialize;

use super::ServerRecords;
use crate::ApiError;
use crate::cloud_catalog::store::{immediate_transaction, int_field, text_field, unavailable};

const KEPT_ENTRIES: i64 = 5000;
const ENTRIES_OF_A_PAGE: i64 = 100;

pub(crate) struct NewLogEntry {
    pub at_ms: i64,
    pub level: &'static str,
    pub text: String,
    pub details: String,
}

#[derive(Serialize)]
pub(crate) struct LogEntry {
    id: i64,
    at_ms: i64,
    level: String,
    text: String,
    details: String,
}

impl ServerRecords {
    pub(crate) async fn add_log_entry(&self, entry: NewLogEntry) -> Result<(), ApiError> {
        let mut db = self.db();
        let mut transaction = immediate_transaction(&mut db).await?;
        toasty::sql::statement(
            "INSERT INTO server_log (at_ms, level, text, details) VALUES (?1, ?2, ?3, ?4)",
        )
        .bind(entry.at_ms)
        .bind(entry.level.to_owned())
        .bind(entry.text)
        .bind(entry.details)
        .exec(&mut transaction)
        .await
        .map_err(|_| unavailable())?;
        toasty::sql::statement(
            "DELETE FROM server_log WHERE id <= (SELECT MAX(id) FROM server_log) - ?1",
        )
        .bind(KEPT_ENTRIES)
        .exec(&mut transaction)
        .await
        .map_err(|_| unavailable())?;
        transaction.commit().await.map_err(|_| unavailable())
    }

    pub(crate) async fn log_entries(
        &self,
        before: i64,
        only_problems: bool,
    ) -> Result<Vec<LogEntry>, ApiError> {
        let rows = toasty::sql::query(
            "SELECT id, at_ms, level, text, details FROM server_log
             WHERE id < ?1 AND (?2 = 0 OR level <> 'info') ORDER BY id DESC LIMIT ?3",
        )
        .bind(before)
        .bind(i64::from(only_problems))
        .bind(ENTRIES_OF_A_PAGE)
        .exec(&mut self.db())
        .await
        .map_err(|_| unavailable())?;
        rows.iter()
            .map(|row| {
                Ok(LogEntry {
                    id: int_field(row, 0)?,
                    at_ms: int_field(row, 1)?,
                    level: text_field(row, 2)?,
                    text: text_field(row, 3)?,
                    details: text_field(row, 4)?,
                })
            })
            .collect()
    }
}
