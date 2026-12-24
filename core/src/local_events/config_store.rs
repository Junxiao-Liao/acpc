use std::collections::BTreeMap;

use acpc_protocol::capabilities::HarnessLoginConfig;
use anyhow::ensure;

use super::database::{LocalEventStore, immediate_transaction, now_ms};
use super::orm;
use crate::registry::{
    DelegationPolicy, FusionProfile, HandoffPolicy, Harness, LocalSettings, Registry,
    StorageSettings, TierMode, validate_harness_id, validate_profile_name,
};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TierPreferenceValues {
    pub model_id: Option<String>,
    pub effort: Option<String>,
    pub revision: i64,
}

impl LocalEventStore {
    pub async fn load_registry(&self) -> anyhow::Result<Registry> {
        let harnesses = self.list_harnesses().await?;
        let settings = self.load_settings().await?;
        Ok(Registry {
            harnesses,
            handoff: settings.handoff,
            additional_directories: settings.additional_directories,
        })
    }

    pub async fn list_harnesses(&self) -> anyhow::Result<BTreeMap<String, Harness>> {
        let mut db = self.db();
        let mut harnesses = BTreeMap::new();
        let rows = orm::HarnessRow::all().exec(&mut db).await?;
        for row in rows {
            let login = row.login_command.map(|command| HarnessLoginConfig {
                command,
                args: Vec::new(),
            });
            harnesses.insert(
                row.harness_id.clone(),
                Harness {
                    command: row.command,
                    args: Vec::new(),
                    env: BTreeMap::new(),
                    login,
                    consumer_subscription: row.consumer_subscription,
                    default_model: row.default_model,
                },
            );
        }

        let arg_rows = orm::HarnessArgRow::all()
            .order_by((
                orm::HarnessArgRow::fields().harness_id().asc(),
                orm::HarnessArgRow::fields().position().asc(),
            ))
            .exec(&mut db)
            .await?;
        for row in arg_rows {
            if let Some(harness) = harnesses.get_mut(&row.harness_id) {
                harness.args.push(row.value);
            }
        }

        let env_rows = orm::HarnessEnvRow::all()
            .order_by((
                orm::HarnessEnvRow::fields().harness_id().asc(),
                orm::HarnessEnvRow::fields().env_key().asc(),
            ))
            .exec(&mut db)
            .await?;
        for row in env_rows {
            if let Some(harness) = harnesses.get_mut(&row.harness_id) {
                harness.env.insert(row.env_key, row.env_value);
            }
        }

        let login_arg_rows = orm::HarnessLoginArgRow::all()
            .order_by((
                orm::HarnessLoginArgRow::fields().harness_id().asc(),
                orm::HarnessLoginArgRow::fields().position().asc(),
            ))
            .exec(&mut db)
            .await?;
        for row in login_arg_rows {
            if let Some(harness) = harnesses.get_mut(&row.harness_id)
                && let Some(login) = harness.login.as_mut()
            {
                login.args.push(row.value);
            }
        }
        Ok(harnesses)
    }

    pub async fn upsert_harness(&self, id: &str, harness: &Harness) -> anyhow::Result<()> {
        validate_harness_id(id)?;
        ensure!(
            !harness.command.trim().is_empty(),
            "harness command must not be empty"
        );
        let _guard = self.writer.lock().await;
        let mut db = self.db();
        upsert_harness_tx(&mut db, id.to_owned(), harness.clone()).await?;
        self.changes.send_replace(());
        Ok(())
    }

    pub async fn delete_harness(&self, id: &str) -> anyhow::Result<bool> {
        let _guard = self.writer.lock().await;
        let mut db = self.db();
        let deleted = delete_harness_tx(&mut db, id.to_owned()).await?;
        if deleted > 0 {
            self.changes.send_replace(());
        }
        Ok(deleted > 0)
    }

    pub async fn set_harness_default_model(
        &self,
        id: &str,
        model_id: Option<&str>,
    ) -> anyhow::Result<bool> {
        let _guard = self.writer.lock().await;
        let mut db = self.db();
        let timestamp = now_ms()?;
        let updated = toasty::sql::statement(
            "UPDATE harnesses SET default_model = ?1, updated_at_ms = ?2 WHERE harness_id = ?3",
        )
        .bind(nullable_text_value(model_id))
        .bind(timestamp)
        .bind(id)
        .exec(&mut db)
        .await?;
        if updated > 0 {
            self.changes.send_replace(());
        }
        Ok(updated > 0)
    }

    pub async fn load_settings(&self) -> anyhow::Result<LocalSettings> {
        let mut db = self.db();
        let mut settings = if let Some(row) = orm::LocalSettingsRow::filter_by_id(1)
            .first()
            .exec(&mut db)
            .await?
        {
            settings_from_row(row)?
        } else {
            LocalSettings::default()
        };
        let dir_rows = orm::AdditionalDirectoryRow::all()
            .order_by(orm::AdditionalDirectoryRow::fields().position().asc())
            .exec(&mut db)
            .await?;
        for row in dir_rows {
            settings.additional_directories.push(row.path);
        }
        Ok(settings)
    }

    pub async fn save_settings(&self, settings: &LocalSettings) -> anyhow::Result<()> {
        let _guard = self.writer.lock().await;
        let mut db = self.db();
        save_settings_tx(&mut db, settings.clone()).await?;
        self.changes.send_replace(());
        Ok(())
    }

    pub async fn list_profiles(&self) -> anyhow::Result<Vec<FusionProfile>> {
        let mut db = self.db();
        let rows = orm::FusionProfileRow::all()
            .order_by(orm::FusionProfileRow::fields().profile_name().asc())
            .exec(&mut db)
            .await?;
        let mut profiles = Vec::new();
        for row in rows {
            profiles.push(FusionProfile {
                name: row.profile_name,
                tier_mode: TierMode::parse(&row.tier_mode)
                    .ok_or_else(|| anyhow::anyhow!("stored profile tier mode is invalid"))?,
                lead_harness: row.lead_harness_id,
                lead_model: row.lead_model_id,
                middle_harness: row.middle_harness_id,
                middle_model: row.middle_model_id,
                worker_harness: row.worker_harness_id,
                worker_model: row.worker_model_id,
                delegation_policy: DelegationPolicy::parse(&row.layering_policy).ok_or_else(
                    || anyhow::anyhow!("stored profile delegation policy is invalid"),
                )?,
            });
        }
        Ok(profiles)
    }

    pub async fn save_profile(&self, profile: &FusionProfile) -> anyhow::Result<()> {
        validate_profile_name(&profile.name)?;
        let _guard = self.writer.lock().await;
        let mut db = self.db();
        orm::FusionProfileRow::upsert_by_profile_name(profile.name.trim().to_owned())
            .tier_mode(profile.tier_mode.as_str().to_owned())
            .lead_harness_id(profile.lead_harness.clone())
            .lead_model_id(nullable_text(profile.lead_model.as_deref()))
            .middle_harness_id(nullable_text(profile.middle_harness.as_deref()))
            .middle_model_id(nullable_text(profile.middle_model.as_deref()))
            .worker_harness_id(nullable_text(profile.worker_harness.as_deref()))
            .worker_model_id(nullable_text(profile.worker_model.as_deref()))
            .layering_policy(profile.delegation_policy.as_str().to_owned())
            .exec(&mut db)
            .await?;
        self.changes.send_replace(());
        Ok(())
    }

    pub async fn delete_profile(&self, name: &str) -> anyhow::Result<bool> {
        let _guard = self.writer.lock().await;
        let mut db = self.db();
        let deleted = orm::FusionProfileRow::filter_by_profile_name(name.to_owned())
            .delete()
            .affected_count()
            .exec(&mut db)
            .await?;
        if deleted > 0 {
            self.changes.send_replace(());
        }
        Ok(deleted > 0)
    }
}

pub(crate) fn nullable_text(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

fn nullable_text_value(value: Option<&str>) -> toasty::stmt::Value {
    match nullable_text(value) {
        Some(text) => toasty::stmt::Value::from(text),
        None => toasty::stmt::Value::Null,
    }
}

fn settings_from_row(row: orm::LocalSettingsRow) -> anyhow::Result<LocalSettings> {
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

async fn delete_harness_tx(db: &mut toasty::Db, id: String) -> anyhow::Result<u64> {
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

async fn upsert_harness_tx(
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

async fn save_settings_tx(db: &mut toasty::Db, settings: LocalSettings) -> anyhow::Result<()> {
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
