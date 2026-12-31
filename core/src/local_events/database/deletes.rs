use super::{LocalEventStore, Uuid, immediate_transaction, session_exists};

impl LocalEventStore {
    pub async fn delete_session(&self, logical_session_id: Uuid) -> anyhow::Result<bool> {
        self.flush_pending_writes().await?;
        self.delete_session_flushed(logical_session_id).await
    }

    pub(crate) async fn delete_session_flushed(
        &self,
        logical_session_id: Uuid,
    ) -> anyhow::Result<bool> {
        let key = logical_session_id.to_string();
        let deleted = self
            .write_exclusively(async move |mut db| {
                let mut transaction = immediate_transaction(&mut db).await?;
                if !session_exists(&mut transaction, &key).await? {
                    transaction.commit().await?;
                    return Ok(false);
                }
                for statement in [
                    "DELETE FROM boards WHERE session_id = ?1",
                    "DELETE FROM subagent_assignments WHERE session_id = ?1",
                    "DELETE FROM session_history_checkpoints WHERE logical_session_id = ?1",
                    "DELETE FROM session_events WHERE logical_session_id = ?1",
                    "DELETE FROM sessions WHERE logical_session_id = ?1",
                ] {
                    toasty::sql::statement(statement)
                        .bind(key.clone())
                        .exec(&mut transaction)
                        .await?;
                }
                transaction.commit().await?;
                Ok(true)
            })
            .await?;
        if deleted {
            self.changes.send_replace(());
        }
        Ok(deleted)
    }
}
