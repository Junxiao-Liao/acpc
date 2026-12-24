use anyhow::ensure;

use super::config_store::nullable_text;
use super::database::{immediate_transaction, now_ms};
use super::orm;
use crate::registry::{
    DelegationPolicy, HandoffPolicy, Harness, LocalSettings, StorageSettings, TierMode,
};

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
        middle_harness: row.middle_harness_id,
        middle_model: row.middle_model_id,
        worker_harness: row.worker_harness_id,
        worker_model: row.worker_model_id,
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
    {
        let lead_model = if settings.lead_harness_id.as_deref() == Some(id.as_str()) {
            None
        } else {
            settings.lead_model_id.clone()
        };
        let middle_model = if settings.middle_harness_id.as_deref() == Some(id.as_str()) {
            None
        } else {
            settings.middle_model_id.clone()
        };
        let worker_model = if settings.worker_harness_id.as_deref() == Some(id.as_str()) {
            None
        } else {
            settings.worker_model_id.clone()
        };
        orm::LocalSettingsRow::filter_by_id(1)
            .update()
            .lead_model_id(lead_model)
            .middle_model_id(middle_model)
            .worker_model_id(worker_model)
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

pub(super) async fn save_settings_tx(
    db: &mut toasty::Db,
    settings: LocalSettings,
) -> anyhow::Result<()> {
    let mut transaction = immediate_transaction(db).await?;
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
        .middle_harness_id(nullable_text(settings.middle_harness.as_deref()))
        .middle_model_id(nullable_text(settings.middle_model.as_deref()))
        .worker_harness_id(nullable_text(settings.worker_harness.as_deref()))
        .worker_model_id(nullable_text(settings.worker_model.as_deref()))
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
        .exec(&mut transaction)
        .await?;
    for (tier, harness, model) in [
        (
            "lead",
            settings.lead_harness.as_deref(),
            settings.lead_model.as_deref(),
        ),
        (
            "middle",
            settings.middle_harness.as_deref(),
            settings.middle_model.as_deref(),
        ),
        (
            "worker",
            settings.worker_harness.as_deref(),
            settings.worker_model.as_deref(),
        ),
    ] {
        if let (Some(harness), Some(model)) = (harness, model) {
            orm::TierModelPreferenceRow::upsert_by_tier_and_harness_id(
                tier.to_owned(),
                harness.to_owned(),
            )
            .model_id(model.to_owned())
            .updated_at_ms(now_ms()?)
            .exec(&mut transaction)
            .await?;
        } else if let Some(harness) = harness {
            orm::TierModelPreferenceRow::filter(
                orm::TierModelPreferenceRow::fields()
                    .tier()
                    .eq(tier.to_owned())
                    .and(
                        orm::TierModelPreferenceRow::fields()
                            .harness_id()
                            .eq(harness.to_owned()),
                    ),
            )
            .delete()
            .exec(&mut transaction)
            .await?;
        }
    }
    orm::AdditionalDirectoryRow::all()
        .delete()
        .exec(&mut transaction)
        .await?;
    let mut seen = std::collections::HashSet::new();
    for (index, dir) in settings.additional_directories.iter().enumerate() {
        let trimmed = dir.trim();
        if trimmed.is_empty() || !seen.insert(trimmed.to_owned()) {
            continue;
        }
        orm::AdditionalDirectoryRow::create()
            .position(index as i64)
            .path(trimmed.to_owned())
            .exec(&mut transaction)
            .await?;
    }
    transaction.commit().await?;
    Ok(())
}
