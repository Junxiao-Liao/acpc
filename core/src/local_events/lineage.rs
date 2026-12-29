use std::collections::HashMap;

use uuid::Uuid;

use super::database::LocalEventStore;

pub(super) async fn turns_in_forks(
    store: &LocalEventStore,
) -> anyhow::Result<HashMap<String, i64>> {
    let mut db = store.db();
    let rows = toasty::sql::query(include_str!("turns_in_forks.sql"))
        .exec(&mut db)
        .await?;
    let forks = rows.iter().filter_map(|row| {
        let fields = &row.as_record()?.fields;
        let fork = crate::db::value_as_string(fields.first()?)?;
        Some((fork, crate::db::value_as_i64(fields.get(1)?)?))
    });
    Ok(forks.collect())
}

impl LocalEventStore {
    pub async fn latest_turn_start(&self, logical_session_id: Uuid) -> anyhow::Result<Option<i64>> {
        let prompts = self.prompts_of_conversation(logical_session_id).await?;
        let latest = prompts.iter().rfind(|prompt| !prompt.steered);
        Ok(latest.map(|prompt| prompt.seq))
    }
}
