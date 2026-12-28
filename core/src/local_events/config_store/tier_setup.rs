use anyhow::{anyhow, ensure};
use rust_i18n::t;

use acpc_protocol::orchestration::Tier;

use super::remembered_choices::{
    load_tier_preferences_tx, write_tier_effort, write_tier_model_preference,
};
use super::transactions::{load_settings_tx, save_settings_tx};
use super::{nullable_text, nullable_text_value};
use crate::local_events::database::{LocalEventStore, immediate_transaction, now_ms};
use crate::local_events::orm;
use crate::registry::{
    ConcurrencyLimit, HarnessDefaults, LocalSettings, TierCandidate, TierSetup,
    validate_concurrency_limits, validate_tier_candidates,
};
use crate::strings::registry::{HARNESS_NOT_REGISTERED, TIER_SETUP_CHANGED};
use crate::tier_preferences::DEFAULT_MODEL_EFFORT_KEY;

#[derive(Debug)]
pub struct StaleTierSetup;

impl std::fmt::Display for StaleTierSetup {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(t!(TIER_SETUP_CHANGED).as_ref())
    }
}

impl std::error::Error for StaleTierSetup {}

impl LocalEventStore {
    pub async fn load_tier_setup(&self) -> anyhow::Result<TierSetup> {
        let mut db = self.db();
        let settings = load_settings_tx(&mut db).await?;
        tier_setup_of(&mut db, &settings).await
    }

    pub(crate) async fn concurrency_limits(&self) -> anyhow::Result<Vec<ConcurrencyLimit>> {
        let mut db = self.db();
        load_concurrency_limits(&mut db).await
    }

    pub async fn save_tier_setup(
        &self,
        setup: TierSetup,
        harness_defaults: Vec<HarnessDefaults>,
        expected_revision: Option<String>,
    ) -> anyhow::Result<LocalSettings> {
        let settings = self
            .write_exclusively(async move |mut db| {
                let mut transaction = immediate_transaction(&mut db).await?;
                let previous = load_settings_tx(&mut transaction).await?;
                if let Some(expected) = expected_revision {
                    let stored = tier_setup_of(&mut transaction, &previous).await?;
                    ensure!(expected == stored.revision()?, StaleTierSetup);
                }
                let lead_effort = setup.lead_effort.clone();
                let mut settings = previous.clone();
                settings.adopt_tier_setup(setup);
                save_settings_tx(&mut transaction, &previous, &settings).await?;
                if let Some(harness) = settings.lead_harness.as_deref() {
                    let choice = TierCandidate::new(harness)
                        .with_model(settings.lead_model.clone())
                        .with_effort(lead_effort);
                    remember_choice(&mut transaction, Tier::Lead, &choice).await?;
                }
                for defaults in &harness_defaults {
                    store_harness_defaults(&mut transaction, defaults).await?;
                }
                transaction.commit().await?;
                Ok(settings)
            })
            .await?;
        self.changes.send_replace(());
        Ok(settings)
    }
}

async fn tier_setup_of(
    executor: &mut dyn toasty::Executor,
    settings: &LocalSettings,
) -> anyhow::Result<TierSetup> {
    let lead_effort = match settings.lead_harness.as_deref() {
        Some(harness) => {
            load_tier_preferences_tx(executor, Tier::Lead, harness)
                .await?
                .effort
        }
        None => None,
    };
    Ok(settings.tier_setup(lead_effort))
}

pub(super) async fn load_candidates(
    executor: &mut dyn toasty::Executor,
    tier: Tier,
) -> anyhow::Result<Vec<TierCandidate>> {
    let rows = orm::TierCandidateRow::filter(
        orm::TierCandidateRow::fields()
            .tier()
            .eq(tier.as_str().to_owned()),
    )
    .order_by(orm::TierCandidateRow::fields().position().asc())
    .exec(executor)
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| TierCandidate {
            note: optional_text(&row.note),
            ..candidate_from_columns(row.harness_id, &row.model_id, &row.effort, row.intelligence)
        })
        .collect())
}

pub(super) async fn store_candidates(
    executor: &mut dyn toasty::Executor,
    tier: Tier,
    candidates: &[TierCandidate],
) -> anyhow::Result<()> {
    let candidates = usable_candidates(executor, candidates).await?;
    orm::TierCandidateRow::filter(
        orm::TierCandidateRow::fields()
            .tier()
            .eq(tier.as_str().to_owned()),
    )
    .delete()
    .exec(&mut *executor)
    .await?;
    for (position, candidate) in (0_i64..).zip(&candidates) {
        orm::TierCandidateRow::create()
            .tier(tier.as_str().to_owned())
            .position(position)
            .harness_id(candidate.harness_id.clone())
            .model_id(candidate.model_id.clone().unwrap_or_default())
            .effort(candidate.effort.clone().unwrap_or_default())
            .intelligence(i64::from(candidate.intelligence))
            .note(candidate.note.clone().unwrap_or_default())
            .exec(&mut *executor)
            .await?;
    }
    for candidate in candidates.iter().rev() {
        remember_choice(executor, tier, candidate).await?;
    }
    Ok(())
}

pub(super) async fn usable_candidates(
    executor: &mut dyn toasty::Executor,
    candidates: &[TierCandidate],
) -> anyhow::Result<Vec<TierCandidate>> {
    let candidates: Vec<TierCandidate> = candidates.iter().map(TierCandidate::trimmed).collect();
    validate_tier_candidates(&candidates)?;
    for candidate in &candidates {
        ensure_registered(executor, &candidate.harness_id).await?;
    }
    Ok(candidates)
}

pub(super) async fn load_concurrency_limits(
    executor: &mut dyn toasty::Executor,
) -> anyhow::Result<Vec<ConcurrencyLimit>> {
    let rows = orm::ConcurrencyLimitRow::all()
        .order_by((
            orm::ConcurrencyLimitRow::fields().harness_id().asc(),
            orm::ConcurrencyLimitRow::fields().model_id().asc(),
        ))
        .exec(executor)
        .await?;
    Ok(rows
        .into_iter()
        .map(|row| ConcurrencyLimit {
            harness_id: row.harness_id,
            model_id: optional_text(&row.model_id),
            max_concurrent: u32::try_from(row.max_concurrent).unwrap_or(u32::MAX),
        })
        .collect())
}

pub(super) async fn store_concurrency_limits(
    executor: &mut dyn toasty::Executor,
    limits: &[ConcurrencyLimit],
) -> anyhow::Result<()> {
    let limits: Vec<ConcurrencyLimit> = limits.iter().map(ConcurrencyLimit::trimmed).collect();
    validate_concurrency_limits(&limits)?;
    orm::ConcurrencyLimitRow::all()
        .delete()
        .exec(&mut *executor)
        .await?;
    for limit in limits {
        ensure_registered(executor, &limit.harness_id).await?;
        orm::ConcurrencyLimitRow::create()
            .harness_id(limit.harness_id)
            .model_id(limit.model_id.unwrap_or_default())
            .max_concurrent(i64::from(limit.max_concurrent))
            .exec(&mut *executor)
            .await?;
    }
    Ok(())
}

pub(super) async fn change_sole_candidate(
    executor: &mut dyn toasty::Executor,
    tier: Tier,
    harness_id: &str,
    change: impl FnOnce(TierCandidate) -> TierCandidate,
) -> anyhow::Result<()> {
    let candidates = load_candidates(executor, tier).await?;
    match <[TierCandidate; 1]>::try_from(candidates) {
        Ok([candidate]) if candidate.harness_id == harness_id => {
            store_candidates(executor, tier, &[change(candidate)]).await
        }
        _ => Ok(()),
    }
}

async fn remember_choice(
    executor: &mut dyn toasty::Executor,
    tier: Tier,
    choice: &TierCandidate,
) -> anyhow::Result<()> {
    let timestamp = now_ms()?;
    let model_id = nullable_text(choice.model_id.as_deref());
    let harness_id = choice.harness_id.as_str();
    write_tier_model_preference(executor, tier, harness_id, model_id.as_deref(), timestamp).await?;
    let effort = nullable_text(choice.effort.as_deref()).unwrap_or_default();
    write_tier_effort(
        executor,
        tier,
        harness_id,
        model_id.as_deref(),
        Some(effort.as_str()),
        timestamp,
    )
    .await
}

async fn store_harness_defaults(
    executor: &mut dyn toasty::Executor,
    defaults: &HarnessDefaults,
) -> anyhow::Result<()> {
    let model_id = nullable_text(defaults.model_id.as_deref());
    toasty::sql::statement(
        "UPDATE harnesses SET default_model = ?1, updated_at_ms = ?2 WHERE harness_id = ?3",
    )
    .bind(nullable_text_value(model_id.as_deref()))
    .bind(now_ms()?)
    .bind(defaults.harness_id.clone())
    .exec(&mut *executor)
    .await?;
    let effort_key = model_id.unwrap_or_else(|| DEFAULT_MODEL_EFFORT_KEY.to_owned());
    match nullable_text(defaults.effort.as_deref()) {
        Some(level) => {
            orm::HarnessModelEffortRow::upsert_by_harness_id_and_model_id(
                defaults.harness_id.clone(),
                effort_key,
            )
            .thought_level(level)
            .updated_at_ms(now_ms()?)
            .exec(executor)
            .await?;
        }
        None => {
            toasty::sql::statement(
                "DELETE FROM harness_model_effort WHERE harness_id = ?1 AND model_id IN (?2, ?3)",
            )
            .bind(defaults.harness_id.clone())
            .bind(effort_key)
            .bind(DEFAULT_MODEL_EFFORT_KEY)
            .exec(executor)
            .await?;
        }
    }
    Ok(())
}

async fn ensure_registered(
    executor: &mut dyn toasty::Executor,
    harness_id: &str,
) -> anyhow::Result<()> {
    orm::HarnessRow::filter_by_harness_id(harness_id.to_owned())
        .first()
        .exec(executor)
        .await?
        .map(|_| ())
        .ok_or_else(|| anyhow!(t!(HARNESS_NOT_REGISTERED, id = harness_id).to_string()))
}

pub(super) fn candidate_from_columns(
    harness_id: String,
    model_id: &str,
    effort: &str,
    intelligence: i64,
) -> TierCandidate {
    let candidate = TierCandidate::new(harness_id)
        .with_model(optional_text(model_id))
        .with_effort(optional_text(effort));
    TierCandidate {
        intelligence: u8::try_from(intelligence).unwrap_or(candidate.intelligence),
        ..candidate
    }
}

pub(super) fn optional_text(value: &str) -> Option<String> {
    nullable_text(Some(value))
}
