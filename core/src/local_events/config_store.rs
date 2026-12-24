use std::collections::BTreeMap;

use acpc_protocol::capabilities::HarnessLoginConfig;
use anyhow::ensure;

use super::config_store_tx::{
    delete_harness_tx, save_settings_tx, settings_from_row, upsert_harness_tx,
};
use super::database::{LocalEventStore, now_ms};
use super::orm;
use crate::registry::{
    DelegationPolicy, FusionProfile, Harness, LocalSettings, Registry, TierMode,
    validate_harness_id, validate_profile_name,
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
        let id = id.to_owned();
        let harness = harness.clone();
        self.write_exclusively(async move |mut db| upsert_harness_tx(&mut db, id, harness).await)
            .await?;
        self.changes.send_replace(());
        Ok(())
    }

    pub async fn delete_harness(&self, id: &str) -> anyhow::Result<bool> {
        let id = id.to_owned();
        let deleted = self
            .write_exclusively(async move |mut db| delete_harness_tx(&mut db, id).await)
            .await?;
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
        let id = id.to_owned();
        let model = nullable_text_value(model_id);
        let updated = self
            .write_exclusively(async move |mut db| {
                let updated = toasty::sql::statement(
                    "UPDATE harnesses SET default_model = ?1, updated_at_ms = ?2 WHERE harness_id = ?3",
                )
                .bind(model)
                .bind(now_ms()?)
                .bind(id)
                .exec(&mut db)
                .await?;
                Ok(updated)
            })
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
        let settings = settings.clone();
        self.write_exclusively(async move |mut db| save_settings_tx(&mut db, settings).await)
            .await?;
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
        let profile = profile.clone();
        self.write_exclusively(async move |mut db| {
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
            Ok(())
        })
        .await?;
        self.changes.send_replace(());
        Ok(())
    }

    pub async fn delete_profile(&self, name: &str) -> anyhow::Result<bool> {
        let name = name.to_owned();
        let deleted = self
            .write_exclusively(async move |mut db| {
                let deleted = orm::FusionProfileRow::filter_by_profile_name(name)
                    .delete()
                    .affected_count()
                    .exec(&mut db)
                    .await?;
                Ok(deleted)
            })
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
