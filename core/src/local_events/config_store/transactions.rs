use anyhow::ensure;
use rust_i18n::t;

use acpc_protocol::orchestration::{DELEGATION_MAX_TIMEOUT_SECS, Tier};

use super::remembered_choices::write_tier_model_preference;
use super::{nullable_text, tier_setup};
use crate::local_events::database::{immediate_transaction, now_ms};
use crate::local_events::orm;
use crate::registry::{
    DelegationPolicy, HandoffPolicy, Harness, LocalSettings, StorageSettings, TierMode,
};
use crate::strings::registry::DELEGATION_TIMEOUT_OUT_OF_RANGE;

pub(super) fn settings_from_row(row: orm::LocalSettingsRow) -> anyhow::Result<LocalSettings> {
    let tier_mode = TierMode::parse(&row.tier_mode)
        .ok_or_else(|| anyhow::anyhow!("stored tier mode is invalid"))?;
    let delegation_policy = DelegationPolicy::parse(&row.layering_policy)
        .ok_or_else(|| anyhow::anyhow!("stored delegation policy is invalid"))?;
    let handoff = row
        .handoff_summarize_harness_id
        .map(|summarize_with| HandoffPolicy {
            summarize_with,
            minimum_events: u64::try_from(row.handoff_minimum_events).unwrap_or(0),
        });
    Ok(LocalSettings {
        tier_mode,
        lead_harness: row.lead_harness_id,
        lead_model: row.lead_model_id,
        middle_candidates: Vec::new(),
        worker_candidates: Vec::new(),
        concurrency_limits: Vec::new(),
        allow_automated_workers: row.allow_automated_workers,
        delegation_policy,
        theme: row.theme,
        approval_mode: row.approval_mode,
        handoff,
        additional_directories: Vec::new(),
        bridge_origin: row.bridge_origin,
        bridge_enabled: row.bridge_enabled,
        delegation_timeout_secs: u64::try_from(row.delegation_timeout_secs)
            .unwrap_or_else(|_| crate::registry::default_delegation_timeout_secs()),
        delegation_include_session_brief: row.delegation_include_session_brief,
        storage: StorageSettings {
            max_sessions: u64::try_from(row.storage_max_sessions)
                .unwrap_or(StorageSettings::default().max_sessions),
            max_session_age_days: u64::try_from(row.storage_max_session_age_days)
                .unwrap_or(StorageSettings::default().max_session_age_days),
            max_db_bytes: u64::try_from(row.storage_max_db_bytes)
                .unwrap_or(StorageSettings::default().max_db_bytes),
        },
    })
}

pub(super) async fn delete_harness_tx(db: &mut toasty::Db, id: String) -> anyhow::Result<u64> {
    let mut transaction = immediate_transaction(db).await?;
    if let Some(settings) = orm::LocalSettingsRow::filter_by_id(1)
        .first()
        .exec(&mut transaction)
        .await?
        && settings.lead_harness_id.as_deref() == Some(id.as_str())
    {
        orm::LocalSettingsRow::filter_by_id(1)
            .update()
            .lead_model_id(None::<String>)
            .exec(&mut transaction)
            .await?;
    }
    let deleted = orm::HarnessRow::filter_by_harness_id(id)
        .delete()
        .affected_count()
        .exec(&mut transaction)
        .await?;
    transaction.commit().await?;
    Ok(deleted)
}

pub(super) async fn upsert_harness_tx(
    db: &mut toasty::Db,
    id: String,
    harness: Harness,
) -> anyhow::Result<()> {
    let mut transaction = immediate_transaction(db).await?;
    let timestamp = now_ms()?;
    let login_cmd = harness
        .login
        .as_ref()
        .map(|login| login.command.trim())
        .filter(|cmd| !cmd.is_empty())
        .map(str::to_owned);
    orm::HarnessRow::upsert_by_harness_id(id.clone())
        .command(harness.command.trim().to_owned())
        .consumer_subscription(harness.consumer_subscription)
        .login_command(nullable_text(login_cmd.as_deref()))
        .default_model(nullable_text(harness.default_model.as_deref()))
        .updated_at_ms(timestamp)
        .on_create(|create| create.created_at_ms(timestamp))
        .exec(&mut transaction)
        .await?;
    orm::HarnessArgRow::filter_by_harness_id(id.clone())
        .delete()
        .exec(&mut transaction)
        .await?;
    for (index, arg) in harness.args.iter().enumerate() {
        orm::HarnessArgRow::create()
            .harness_id(id.clone())
            .position(index as i64)
            .value(arg.clone())
            .exec(&mut transaction)
            .await?;
    }
    orm::HarnessEnvRow::filter_by_harness_id(id.clone())
        .delete()
        .exec(&mut transaction)
        .await?;
    for (key, value) in &harness.env {
        ensure!(
            !key.trim().is_empty(),
            "environment variable key must not be empty"
        );
        orm::HarnessEnvRow::create()
            .harness_id(id.clone())
            .env_key(key.clone())
            .env_value(value.clone())
            .exec(&mut transaction)
            .await?;
    }
    orm::HarnessLoginArgRow::filter_by_harness_id(id.clone())
        .delete()
        .exec(&mut transaction)
        .await?;
    if let Some(login) = harness.login.as_ref().filter(|_| login_cmd.is_some()) {
        for (index, arg) in login.args.iter().enumerate() {
            orm::HarnessLoginArgRow::create()
                .harness_id(id.clone())
                .position(index as i64)
                .value(arg.clone())
                .exec(&mut transaction)
                .await?;
        }
    }
    if let Some(settings) = orm::LocalSettingsRow::filter_by_id(1)
        .first()
        .exec(&mut transaction)
        .await?
        && settings.lead_harness_id.is_none()
    {
        orm::LocalSettingsRow::filter_by_id(1)
            .update()
            .lead_harness_id(Some(id.clone()))
            .exec(&mut transaction)
            .await?;
    }
    transaction.commit().await?;
    Ok(())
}

pub(super) async fn load_settings_tx(
    executor: &mut dyn toasty::Executor,
) -> anyhow::Result<LocalSettings> {
    let stored = orm::LocalSettingsRow::filter_by_id(1)
        .first()
        .exec(&mut *executor)
        .await?;
    let mut settings = stored.map_or_else(|| Ok(LocalSettings::default()), settings_from_row)?;
    settings.additional_directories = orm::AdditionalDirectoryRow::all()
        .order_by(orm::AdditionalDirectoryRow::fields().position().asc())
        .exec(&mut *executor)
        .await?
        .into_iter()
        .map(|row| row.path)
        .collect();
    settings.middle_candidates = tier_setup::load_candidates(executor, Tier::Middle).await?;
    settings.worker_candidates = tier_setup::load_candidates(executor, Tier::Worker).await?;
    settings.concurrency_limits = tier_setup::load_concurrency_limits(executor).await?;
    Ok(settings)
}

pub(super) async fn save_settings_tx(
    executor: &mut dyn toasty::Executor,
    previous: &LocalSettings,
    settings: &LocalSettings,
) -> anyhow::Result<()> {
    if previous.delegation_timeout_secs != settings.delegation_timeout_secs {
        validate_delegation_timeout(settings.delegation_timeout_secs)?;
    }
    save_settings_row(executor, settings).await?;
    if let Some(harness) = settings.lead_harness.as_deref() {
        write_tier_model_preference(
            executor,
            Tier::Lead,
            harness,
            settings.lead_model.as_deref(),
            now_ms()?,
        )
        .await?;
    }
    for (tier, before, after) in [
        (
            Tier::Middle,
            &previous.middle_candidates,
            &settings.middle_candidates,
        ),
        (
            Tier::Worker,
            &previous.worker_candidates,
            &settings.worker_candidates,
        ),
    ] {
        if before != after {
            tier_setup::store_candidates(executor, tier, after).await?;
        }
    }
    if previous.concurrency_limits != settings.concurrency_limits {
        tier_setup::store_concurrency_limits(executor, &settings.concurrency_limits).await?;
    }
    if previous.additional_directories != settings.additional_directories {
        save_additional_directories(executor, &settings.additional_directories).await?;
    }
    Ok(())
}

fn validate_delegation_timeout(seconds: u64) -> anyhow::Result<()> {
    ensure!(
        (1..=DELEGATION_MAX_TIMEOUT_SECS).contains(&seconds),
        t!(
            DELEGATION_TIMEOUT_OUT_OF_RANGE,
            max = DELEGATION_MAX_TIMEOUT_SECS
        )
        .to_string()
    );
    Ok(())
}

async fn save_settings_row(
    executor: &mut dyn toasty::Executor,
    settings: &LocalSettings,
) -> anyhow::Result<()> {
    let handoff_harness = settings
        .handoff
        .as_ref()
        .map(|policy| policy.summarize_with.as_str());
    let handoff_min = settings
        .handoff
        .as_ref()
        .and_then(|policy| i64::try_from(policy.minimum_events).ok())
        .unwrap_or(0);
    orm::LocalSettingsRow::upsert_by_id(1)
        .tier_mode(settings.tier_mode.as_str().to_owned())
        .lead_harness_id(nullable_text(settings.lead_harness.as_deref()))
        .lead_model_id(nullable_text(settings.lead_model.as_deref()))
        .allow_automated_workers(settings.allow_automated_workers)
        .layering_policy(settings.delegation_policy.as_str().to_owned())
        .theme(settings.theme.trim().to_owned())
        .approval_mode(settings.approval_mode.trim().to_owned())
        .handoff_summarize_harness_id(nullable_text(handoff_harness))
        .handoff_minimum_events(handoff_min)
        .bridge_origin(nullable_text(settings.bridge_origin.as_deref()))
        .bridge_enabled(settings.bridge_enabled)
        .delegation_timeout_secs(i64::try_from(settings.delegation_timeout_secs).unwrap_or(600))
        .storage_max_sessions(i64::try_from(settings.storage.max_sessions).unwrap_or(i64::MAX))
        .storage_max_session_age_days(
            i64::try_from(settings.storage.max_session_age_days).unwrap_or(i64::MAX),
        )
        .storage_max_db_bytes(i64::try_from(settings.storage.max_db_bytes).unwrap_or(i64::MAX))
        .delegation_include_session_brief(settings.delegation_include_session_brief)
        .exec(executor)
        .await?;
    Ok(())
}

async fn save_additional_directories(
    executor: &mut dyn toasty::Executor,
    directories: &[String],
) -> anyhow::Result<()> {
    orm::AdditionalDirectoryRow::all()
        .delete()
        .exec(&mut *executor)
        .await?;
    let mut seen = std::collections::HashSet::new();
    for (index, dir) in directories.iter().enumerate() {
        let trimmed = dir.trim();
        if trimmed.is_empty() || !seen.insert(trimmed.to_owned()) {
            continue;
        }
        orm::AdditionalDirectoryRow::create()
            .position(index as i64)
            .path(trimmed.to_owned())
            .exec(&mut *executor)
            .await?;
    }
    Ok(())
}
