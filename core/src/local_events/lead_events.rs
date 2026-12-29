use acpc_protocol::events::Event;
use uuid::Uuid;

use super::LocalEventStore;

impl LocalEventStore {
    pub(crate) async fn lead_events(
        &self,
        logical_session_id: Uuid,
        up_to_seq: i64,
    ) -> anyhow::Result<Vec<Event>> {
        let rows = toasty::sql::query(include_str!("lead_events.sql"))
            .bind(logical_session_id.to_string())
            .bind(up_to_seq)
            .exec(&mut self.db())
            .await?;
        let events = rows.iter().filter_map(|row| {
            let payload = crate::db::value_as_string(row.as_record()?.fields.first()?)?;
            serde_json::from_str(&payload).ok()
        });
        Ok(events.collect())
    }

    pub(crate) async fn latest_context_window(
        &self,
        logical_session_id: Uuid,
        up_to_seq: i64,
    ) -> anyhow::Result<Option<u64>> {
        let rows = toasty::sql::query(include_str!("latest_context_window.sql"))
            .bind(logical_session_id.to_string())
            .bind(up_to_seq)
            .exec(&mut self.db())
            .await?;
        let size = rows
            .first()
            .and_then(|row| crate::db::value_as_i64(row.as_record()?.fields.first()?));
        Ok(size
            .and_then(|size| u64::try_from(size).ok())
            .filter(|size| *size > 0))
    }
}
