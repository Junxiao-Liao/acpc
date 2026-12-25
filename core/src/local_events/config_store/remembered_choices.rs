use anyhow::ensure;

use acpc_protocol::orchestration::Tier;

use super::tier_setup::{change_sole_candidate, load_candidates};
use super::{TierPreferenceValues, nullable_text};
use crate::local_events::database::{LocalEventStore, immediate_transaction, now_ms};
use crate::local_events::orm;
use crate::tier_preferences::DEFAULT_MODEL_EFFORT_KEY;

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
            !harness_id.trim().is_empty() && !thought_level.trim().is_empty(),
            "model effort harness and value must not be empty"
        );
        let harness_id = harness_id.trim().to_owned();
        let model_id = model_id.trim().to_owned();
        let thought_level = thought_level.trim().to_owned();
        self.write_exclusively(async move |mut db| {
            orm::HarnessModelEffortRow::upsert_by_harness_id_and_model_id(harness_id, model_id)
                .thought_level(thought_level)
                .updated_at_ms(now_ms()?)
                .exec(&mut db)
                .await?;
            Ok(())
        })
        .await?;
        self.changes.send_replace(());
        Ok(())
    }

    pub async fn clear_model_effort(&self, harness_id: &str, model_id: &str) -> anyhow::Result<()> {
        ensure!(
            !harness_id.trim().is_empty(),
            "model effort harness must not be empty"
        );
        let harness_id = harness_id.trim().to_owned();
        let model_id = model_id.trim().to_owned();
        self.write_exclusively(async move |mut db| {
            toasty::sql::statement(
                "DELETE FROM harness_model_effort WHERE harness_id = ?1 AND model_id IN (?2, ?3)",
            )
            .bind(harness_id)
            .bind(model_id)
            .bind(DEFAULT_MODEL_EFFORT_KEY)
            .exec(&mut db)
            .await?;
            Ok(())
        })
        .await?;
        self.changes.send_replace(());
        Ok(())
    }

    pub async fn get_tier_preferences(
        &self,
        tier: Tier,
        harness_id: &str,
    ) -> anyhow::Result<TierPreferenceValues> {
        let mut db = self.db();
        load_tier_preferences_tx(&mut db, tier, harness_id).await
    }

    pub async fn get_tier_model_effort(
        &self,
        tier: Tier,
        harness_id: &str,
        model_id: &str,
    ) -> anyhow::Result<Option<String>> {
        let mut db = self.db();
        exact_tier_effort(&mut db, tier, harness_id, model_id).await
    }

    pub async fn set_tier_model_effort(
        &self,
        tier: Tier,
        harness_id: &str,
        model_id: &str,
        thought_level: &str,
    ) -> anyhow::Result<()> {
        ensure!(
            !harness_id.trim().is_empty() && !thought_level.trim().is_empty(),
            "tier effort harness and value must not be empty"
        );
        let harness_id = harness_id.trim().to_owned();
        let model_id = model_id.trim().to_owned();
        let thought_level = thought_level.trim().to_owned();
        self.write_exclusively(async move |mut db| {
            let mut transaction = immediate_transaction(&mut db).await?;
            orm::TierModelEffortRow::upsert_by_tier_and_harness_id_and_model_id(
                tier.as_str().to_owned(),
                harness_id.clone(),
                model_id.clone(),
            )
            .thought_level(thought_level.clone())
            .updated_at_ms(now_ms()?)
            .exec(&mut transaction)
            .await?;
            if tier != Tier::Lead {
                change_sole_candidate(&mut transaction, tier, &harness_id, |candidate| {
                    if candidate.model_id.as_deref().unwrap_or_default() == model_id {
                        candidate.with_effort(Some(thought_level))
                    } else {
                        candidate
                    }
                })
                .await?;
            }
            transaction.commit().await?;
            Ok(())
        })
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
        let effort = effort.map(str::trim).map(str::to_owned);
        let harness = harness_id.to_owned();
        self.write_exclusively(async move |mut db| {
            let mut transaction = immediate_transaction(&mut db).await?;
            let current_revision = current_tier_revision(&mut transaction, tier, &harness).await?;
            if let Some(expected) = expected_revision {
                ensure!(
                    expected == current_revision,
                    "tier preferences changed concurrently; reload and retry"
                );
            }
            let timestamp = now_ms()?;
            write_tier_model_preference(
                &mut transaction,
                tier,
                &harness,
                model_id.as_deref(),
                timestamp,
            )
            .await?;
            write_tier_effort(
                &mut transaction,
                tier,
                &harness,
                model_id.as_deref(),
                effort.as_deref(),
                timestamp,
            )
            .await?;
            let model_id = nullable_text(model_id.as_deref());
            if tier == Tier::Lead {
                orm::LocalSettingsRow::filter(
                    orm::LocalSettingsRow::fields()
                        .lead_harness_id()
                        .eq(Some(harness.clone())),
                )
                .update()
                .lead_model_id(model_id)
                .exec(&mut transaction)
                .await?;
            } else {
                let effort = match nullable_text(effort.as_deref()) {
                    None if effort.is_none() => {
                        remembered_effort(&mut transaction, tier, &harness, model_id.as_deref())
                            .await?
                    }
                    chosen => chosen,
                };
                change_sole_candidate(&mut transaction, tier, &harness, |candidate| {
                    candidate.with_model(model_id).with_effort(effort)
                })
                .await?;
            }
            transaction.commit().await?;
            Ok(())
        })
        .await?;
        self.changes.send_replace(());
        self.get_tier_preferences(tier, harness_id).await
    }
}

pub(super) async fn load_tier_preferences_tx(
    executor: &mut dyn toasty::Executor,
    tier: Tier,
    harness_id: &str,
) -> anyhow::Result<TierPreferenceValues> {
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
    .exec(&mut *executor)
    .await?;
    let mut model_id = None;
    let mut revision = 0_i64;
    if let Some(row) = preference {
        revision = revision.max(row.updated_at_ms);
        model_id = Some(row.model_id);
    }
    let effort_rows = orm::TierModelEffortRow::filter(
        orm::TierModelEffortRow::fields()
            .tier()
            .eq(tier.as_str().to_owned())
            .and(
                orm::TierModelEffortRow::fields()
                    .harness_id()
                    .eq(harness_id.to_owned()),
            ),
    )
    .exec(&mut *executor)
    .await?;
    let mut exact_effort = None;
    let mut default_effort = None;
    for row in effort_rows {
        revision = revision.max(row.updated_at_ms);
        if model_id.as_deref() == Some(row.model_id.as_str()) {
            exact_effort = Some(row.thought_level);
        } else if row.model_id.trim().is_empty() {
            default_effort = Some(row.thought_level);
        }
    }
    let remembered = TierPreferenceValues {
        model_id,
        effort: exact_effort.or(default_effort),
        revision,
    };
    if tier == Tier::Lead {
        return Ok(remembered);
    }
    let candidate = load_candidates(executor, tier)
        .await?
        .into_iter()
        .find(|candidate| candidate.harness_id == harness_id);
    Ok(match candidate {
        Some(candidate) => TierPreferenceValues {
            model_id: candidate.model_id,
            effort: candidate.effort,
            revision,
        },
        None => remembered,
    })
}

async fn exact_tier_effort(
    executor: &mut dyn toasty::Executor,
    tier: Tier,
    harness_id: &str,
    model_id: &str,
) -> anyhow::Result<Option<String>> {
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
    .exec(executor)
    .await?;
    Ok(row.map(|row| row.thought_level))
}

async fn remembered_effort(
    executor: &mut dyn toasty::Executor,
    tier: Tier,
    harness_id: &str,
    model_id: Option<&str>,
) -> anyhow::Result<Option<String>> {
    if let Some(model_id) = model_id
        && let Some(effort) = exact_tier_effort(executor, tier, harness_id, model_id).await?
    {
        return Ok(Some(effort));
    }
    exact_tier_effort(executor, tier, harness_id, DEFAULT_MODEL_EFFORT_KEY).await
}

async fn current_tier_revision(
    executor: &mut dyn toasty::Executor,
    tier: Tier,
    harness_id: &str,
) -> anyhow::Result<i64> {
    let preference_rows = toasty::sql::query(
        "SELECT COALESCE(MAX(updated_at_ms), 0) FROM tier_model_preferences WHERE tier = ?1 AND harness_id = ?2",
    )
    .bind(tier.as_str())
    .bind(harness_id)
    .exec(executor)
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
    .exec(executor)
    .await?;
    if let Some(value) = effort_rows
        .first()
        .and_then(|row| row.as_record())
        .and_then(|record| record.fields.first())
        .and_then(crate::db::value_as_i64)
    {
        current_revision = current_revision.max(value);
    }
    Ok(current_revision)
}

pub(super) async fn write_tier_model_preference(
    executor: &mut dyn toasty::Executor,
    tier: Tier,
    harness_id: &str,
    model_id: Option<&str>,
    timestamp: i64,
) -> anyhow::Result<()> {
    if let Some(model) = model_id {
        orm::TierModelPreferenceRow::upsert_by_tier_and_harness_id(
            tier.as_str().to_owned(),
            harness_id.to_owned(),
        )
        .model_id(model.to_owned())
        .updated_at_ms(timestamp)
        .exec(executor)
        .await?;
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
        .exec(executor)
        .await?;
    }
    Ok(())
}

pub(super) async fn write_tier_effort(
    executor: &mut dyn toasty::Executor,
    tier: Tier,
    harness_id: &str,
    model_id: Option<&str>,
    effort: Option<&str>,
    timestamp: i64,
) -> anyhow::Result<()> {
    let Some(level) = effort else {
        return Ok(());
    };
    let effort_model = model_id.unwrap_or(DEFAULT_MODEL_EFFORT_KEY);
    if level.is_empty() {
        toasty::sql::statement(
            "DELETE FROM tier_model_effort WHERE tier = ?1 AND harness_id = ?2 AND model_id IN (?3, ?4)",
        )
        .bind(tier.as_str())
        .bind(harness_id)
        .bind(effort_model)
        .bind(DEFAULT_MODEL_EFFORT_KEY)
        .exec(executor)
        .await?;
    } else {
        orm::TierModelEffortRow::upsert_by_tier_and_harness_id_and_model_id(
            tier.as_str().to_owned(),
            harness_id.to_owned(),
            effort_model.to_owned(),
        )
        .thought_level(level.to_owned())
        .updated_at_ms(timestamp)
        .exec(executor)
        .await?;
    }
    Ok(())
}
