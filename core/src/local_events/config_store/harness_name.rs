use anyhow::ensure;
use rust_i18n::t;

use super::transactions::{delete_harness_row, write_harness};
use super::validate_harness;
use crate::local_events::database::{LocalEventStore, immediate_transaction};
use crate::local_events::orm;
use crate::registry::Harness;
use crate::strings::registry::HARNESS_NAME_TAKEN;

const COLUMNS_THAT_NAME_A_HARNESS: [(&str, &str); 13] = [
    ("harness_models", "harness_id"),
    ("harness_effort_options", "harness_id"),
    ("harness_model_effort_options", "harness_id"),
    ("harness_model_effort_probes", "harness_id"),
    ("harness_model_effort", "harness_id"),
    ("tier_model_preferences", "harness_id"),
    ("tier_model_effort", "harness_id"),
    ("tier_candidates", "harness_id"),
    ("concurrency_limits", "harness_id"),
    ("fusion_profile_candidates", "harness_id"),
    ("fusion_profiles", "lead_harness_id"),
    ("local_settings", "lead_harness_id"),
    ("local_settings", "handoff_summarize_harness_id"),
];

impl LocalEventStore {
    pub async fn save_harness_under_free_name(
        &self,
        previous_name: Option<&str>,
        name: &str,
        harness: &Harness,
    ) -> anyhow::Result<()> {
        if previous_name == Some(name) {
            return self.upsert_harness(name, harness).await;
        }
        validate_harness(name, harness)?;
        let previous_name = previous_name.map(str::to_owned);
        let name = name.to_owned();
        let harness = harness.clone();
        self.write_exclusively(async move |mut db| {
            let mut transaction = immediate_transaction(&mut db).await?;
            let taken = orm::HarnessRow::filter_by_harness_id(name.clone())
                .first()
                .exec(&mut transaction)
                .await?
                .is_some();
            ensure!(!taken, t!(HARNESS_NAME_TAKEN, id = name).to_string());
            write_harness(&mut transaction, &name, harness).await?;
            if let Some(previous_name) = previous_name {
                point_to_new_name(&mut transaction, &previous_name, &name).await?;
                delete_harness_row(&mut transaction, previous_name).await?;
            }
            transaction.commit().await?;
            Ok(())
        })
        .await?;
        self.changes.send_replace(());
        Ok(())
    }
}

async fn point_to_new_name(
    executor: &mut dyn toasty::Executor,
    previous_name: &str,
    name: &str,
) -> anyhow::Result<()> {
    for (table, column) in COLUMNS_THAT_NAME_A_HARNESS {
        toasty::sql::statement(format!(
            "UPDATE {table} SET {column} = ?1 WHERE {column} = ?2"
        ))
        .bind(name.to_owned())
        .bind(previous_name.to_owned())
        .exec(&mut *executor)
        .await?;
    }
    Ok(())
}
