use anyhow::ensure;

use acpc_protocol::orchestration::Tier;

use super::config_store::{TierPreferenceValues, nullable_text};
use super::database::{LocalEventStore, immediate_transaction, now_ms};
use super::orm;

impl LocalEventStore {
    pub async fn list_all_model_efforts(
        &self,
    ) -> anyhow::Result<
        std::collections::BTreeMap<String, std::collections::BTreeMap<String, String>>,
    > {
        let mut db = self.db();
        let rows = orm::HarnessModelEffortRow::all()
            .order_by((
                orm::HarnessModelEffortRow::fields().harness_id().asc(),
                orm::HarnessModelEffortRow::fields().model_id().asc(),
            ))
            .exec(&mut db)
            .await?;
        let mut by_harness = std::collections::BTreeMap::new();
        for row in rows {
            by_harness
                .entry(row.harness_id)
                .or_insert_with(std::collections::BTreeMap::new)
                .insert(row.model_id, row.thought_level);
        }
        Ok(by_harness)
    }

    pub async fn get_model_effort(
        &self,
        harness_id: &str,
        model_id: &str,
    ) -> anyhow::Result<Option<String>> {
        let mut db = self.db();
        let row = orm::HarnessModelEffortRow::filter(
            orm::HarnessModelEffortRow::fields()
                .harness_id()
                .eq(harness_id.to_owned())
                .and(
                    orm::HarnessModelEffortRow::fields()
                        .model_id()
                        .eq(model_id.to_owned()),
                ),
        )
        .first()
        .exec(&mut db)
        .await?;
        Ok(row.and_then(|row| (!row.thought_level.is_empty()).then_some(row.thought_level)))
    }

    pub async fn set_model_effort(
        &self,
        harness_id: &str,
        model_id: &str,
        thought_level: &str,
    ) -> anyhow::Result<()> {
        ensure!(
            !harness_id.trim().is_empty()
                && !model_id.trim().is_empty()
                && !thought_level.trim().is_empty(),
            "model effort keys and value must not be empty"
        );
        let _guard = self.writer.lock().await;
        let mut db = self.db();
        let mut transaction = immediate_transaction(&mut db).await?;
        orm::HarnessModelEffortRow::upsert_by_harness_id_and_model_id(
            harness_id.trim().to_owned(),
            model_id.trim().to_owned(),
        )
        .thought_level(thought_level.trim().to_owned())
        .updated_at_ms(now_ms()?)
        .exec(&mut transaction)
        .await?;
        transaction.commit().await?;
        self.changes.send_replace(());
        Ok(())
    }

    pub async fn get_tier_preferences(
        &self,
        tier: Tier,
        harness_id: &str,
    ) -> anyhow::Result<TierPreferenceValues> {
        let mut db = self.db();
        let preference = orm::TierModelPreferenceRow::filter(
            orm::TierModelPreferenceRow::fields()
                .tier()
                .eq(tier.as_str().to_owned())
                .and(
                    orm::TierModelPreferenceRow::fields()
                        .harness_id()
                        .eq(harness_id.to_owned()),
                ),
        )
        .first()
        .exec(&mut db)
        .await?;
        let mut model_id = None;
        let mut revision = 0_i64;
        if let Some(row) = preference {
            revision = revision.max(row.updated_at_ms);
            model_id = Some(row.model_id);
        }
        let mut effort = None;
        if let Some(model) = model_id.as_deref() {
            let effort_row = orm::TierModelEffortRow::filter(
                orm::TierModelEffortRow::fields()
                    .tier()
                    .eq(tier.as_str().to_owned())
                    .and(
                        orm::TierModelEffortRow::fields()
                            .harness_id()
                            .eq(harness_id.to_owned()),
                    )
                    .and(
                        orm::TierModelEffortRow::fields()
                            .model_id()
                            .eq(model.to_owned()),
                    ),
            )
            .first()
            .exec(&mut db)
            .await?;
            if let Some(row) = effort_row {
                revision = revision.max(row.updated_at_ms);
                effort = Some(row.thought_level);
            }
        }
        Ok(TierPreferenceValues {
            model_id,
            effort,
            revision,
        })
    }

    pub async fn get_tier_model_effort(
        &self,
        tier: Tier,
        harness_id: &str,
        model_id: &str,
    ) -> anyhow::Result<Option<String>> {
        let mut db = self.db();
        let row = orm::TierModelEffortRow::filter(
            orm::TierModelEffortRow::fields()
                .tier()
                .eq(tier.as_str().to_owned())
                .and(
                    orm::TierModelEffortRow::fields()
                        .harness_id()
                        .eq(harness_id.to_owned()),
                )
                .and(
                    orm::TierModelEffortRow::fields()
                        .model_id()
                        .eq(model_id.to_owned()),
                ),
        )
        .first()
        .exec(&mut db)
        .await?;
        Ok(row.map(|row| row.thought_level))
    }

    pub async fn set_tier_model_effort(
        &self,
        tier: Tier,
        harness_id: &str,
        model_id: &str,
        thought_level: &str,
    ) -> anyhow::Result<()> {
        ensure!(
            !harness_id.trim().is_empty()
                && !model_id.trim().is_empty()
                && !thought_level.trim().is_empty(),
            "tier effort keys and value must not be empty"
        );
        let _guard = self.writer.lock().await;
        let mut db = self.db();
        orm::TierModelEffortRow::upsert_by_tier_and_harness_id_and_model_id(
            tier.as_str().to_owned(),
            harness_id.trim().to_owned(),
            model_id.trim().to_owned(),
        )
        .thought_level(thought_level.trim().to_owned())
        .updated_at_ms(now_ms()?)
        .exec(&mut db)
        .await?;
        self.changes.send_replace(());
        Ok(())
    }

    pub async fn set_tier_preferences(
        &self,
        tier: Tier,
        harness_id: &str,
        model_id: Option<&str>,
        effort: Option<&str>,
        expected_revision: Option<i64>,
    ) -> anyhow::Result<TierPreferenceValues> {
        ensure!(
            !harness_id.trim().is_empty(),
            "tier preference harness must not be empty"
        );
        let model_id = model_id
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned);
        let effort = effort
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned);
        if effort.is_some() {
            ensure!(model_id.is_some(), "tier effort requires a selected model");
        }
        let _guard = self.writer.lock().await;
        let mut db = self.db();
        let mut transaction = immediate_transaction(&mut db).await?;
        let preference_rows = toasty::sql::query(
            "SELECT COALESCE(MAX(updated_at_ms), 0) FROM tier_model_preferences WHERE tier = ?1 AND harness_id = ?2",
        )
        .bind(tier.as_str())
        .bind(harness_id)
        .exec(&mut transaction)
        .await?;
        let mut current_revision = preference_rows
            .first()
            .and_then(|row| row.as_record())
            .and_then(|record| record.fields.first())
            .and_then(crate::db::value_as_i64)
            .unwrap_or(0);
        let effort_rows = toasty::sql::query(
            "SELECT COALESCE(MAX(updated_at_ms), 0) FROM tier_model_effort WHERE tier = ?1 AND harness_id = ?2",
        )
        .bind(tier.as_str())
        .bind(harness_id)
        .exec(&mut transaction)
        .await?;
        if let Some(value) = effort_rows
            .first()
            .and_then(|row| row.as_record())
            .and_then(|record| record.fields.first())
            .and_then(crate::db::value_as_i64)
        {
            current_revision = current_revision.max(value);
        }
        if let Some(expected) = expected_revision {
            ensure!(
                expected == current_revision,
                "tier preferences changed concurrently; reload and retry"
            );
        }
        let timestamp = now_ms()?;
        if let Some(model) = model_id.as_deref() {
            orm::TierModelPreferenceRow::upsert_by_tier_and_harness_id(
                tier.as_str().to_owned(),
                harness_id.to_owned(),
            )
            .model_id(model.to_owned())
            .updated_at_ms(timestamp)
            .exec(&mut transaction)
            .await?;
            if let Some(level) = effort.as_deref() {
                orm::TierModelEffortRow::upsert_by_tier_and_harness_id_and_model_id(
                    tier.as_str().to_owned(),
                    harness_id.to_owned(),
                    model.to_owned(),
                )
                .thought_level(level.to_owned())
                .updated_at_ms(timestamp)
                .exec(&mut transaction)
                .await?;
                orm::HarnessModelEffortRow::upsert_by_harness_id_and_model_id(
                    harness_id.to_owned(),
                    model.to_owned(),
                )
                .thought_level(level.to_owned())
                .updated_at_ms(timestamp)
                .exec(&mut transaction)
                .await?;
            }
        } else {
            orm::TierModelPreferenceRow::filter(
                orm::TierModelPreferenceRow::fields()
                    .tier()
                    .eq(tier.as_str().to_owned())
                    .and(
                        orm::TierModelPreferenceRow::fields()
                            .harness_id()
                            .eq(harness_id.to_owned()),
                    ),
            )
            .delete()
            .exec(&mut transaction)
            .await?;
            orm::TierModelEffortRow::filter(
                orm::TierModelEffortRow::fields()
                    .tier()
                    .eq(tier.as_str().to_owned())
                    .and(
                        orm::TierModelEffortRow::fields()
                            .harness_id()
                            .eq(harness_id.to_owned()),
                    ),
            )
            .delete()
            .exec(&mut transaction)
            .await?;
        }
        let model_value = nullable_text(model_id.as_deref());
        match tier {
            Tier::Lead => {
                orm::LocalSettingsRow::filter_by_id(1)
                    .update()
                    .lead_model_id(model_value)
                    .exec(&mut transaction)
                    .await?;
            }
            Tier::Middle => {
                orm::LocalSettingsRow::filter_by_id(1)
                    .update()
                    .middle_model_id(model_value)
                    .exec(&mut transaction)
                    .await?;
            }
            Tier::Worker => {
                orm::LocalSettingsRow::filter_by_id(1)
                    .update()
                    .worker_model_id(model_value)
                    .exec(&mut transaction)
                    .await?;
            }
        }
        transaction.commit().await?;
        self.changes.send_replace(());
        Ok(TierPreferenceValues {
            model_id,
            effort,
            revision: timestamp,
        })
    }
}
