use std::collections::BTreeMap;

use acpc_protocol::capabilities::HarnessLoginConfig;
use acpc_protocol::orchestration::Tier;
use anyhow::ensure;
use rust_i18n::t;

use super::database::{LocalEventStore, immediate_transaction, now_ms};
use super::orm;
use crate::registry::{Harness, LocalSettings, Registry, validate_harness_id};
use crate::strings::registry::HARNESS_COMMAND_EMPTY;

mod harness_name;
mod profiles;
mod remembered_choices;
mod tier_setup;
mod transactions;

pub use harness_name::{HarnessNameTaken, HarnessNotFound};
use remembered_choices::load_tier_preferences_tx;
pub use tier_setup::StaleTierSetup;
use transactions::{delete_harness_row, load_settings_tx, save_settings_tx, write_harness};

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
        validate_harness(id, harness)?;
        let id = id.to_owned();
        let harness = harness.clone();
        self.write_exclusively(async move |mut db| {
            let mut transaction = immediate_transaction(&mut db).await?;
            write_harness(&mut transaction, &id, harness).await?;
            transaction.commit().await?;
            Ok(())
        })
        .await?;
        self.changes.send_replace(());
        Ok(())
    }

    pub async fn delete_harness(&self, id: &str) -> anyhow::Result<bool> {
        let id = id.to_owned();
        let deleted = self
            .write_exclusively(async move |mut db| {
                let mut transaction = immediate_transaction(&mut db).await?;
                let deleted = delete_harness_row(&mut transaction, id).await?;
                transaction.commit().await?;
                Ok(deleted)
            })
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
        let model = nullable_text(model_id);
        let updated = self
            .write_exclusively(async move |mut db| {
                let exists = orm::HarnessRow::filter_by_harness_id(id.clone())
                    .first()
                    .exec(&mut db)
                    .await?
                    .is_some();
                if !exists {
                    return Ok(false);
                }
                orm::HarnessRow::filter_by_harness_id(id)
                    .update()
                    .default_model(model)
                    .updated_at_ms(now_ms()?)
                    .exec(&mut db)
                    .await?;
                Ok(true)
            })
            .await?;
        if updated {
            self.changes.send_replace(());
        }
        Ok(updated)
    }

    pub async fn load_settings(&self) -> anyhow::Result<LocalSettings> {
        let mut db = self.db();
        load_settings_tx(&mut db).await
    }

    pub async fn choose_lead_harness(&self, harness_id: &str) -> anyhow::Result<LocalSettings> {
        let harness_id = harness_id.to_owned();
        let settings = self
            .write_exclusively(async move |mut db| {
                let mut transaction = immediate_transaction(&mut db).await?;
                let previous = load_settings_tx(&mut transaction).await?;
                if previous.lead_harness.as_deref() == Some(harness_id.as_str()) {
                    return Ok(previous);
                }
                let remembered =
                    load_tier_preferences_tx(&mut transaction, Tier::Lead, &harness_id).await?;
                let settings = LocalSettings {
                    lead_harness: Some(harness_id),
                    lead_model: remembered.model_id,
                    ..previous.clone()
                };
                save_settings_tx(&mut transaction, &previous, &settings).await?;
                transaction.commit().await?;
                Ok(settings)
            })
            .await?;
        self.changes.send_replace(());
        Ok(settings)
    }

    pub async fn save_settings(&self, settings: &LocalSettings) -> anyhow::Result<()> {
        let settings = settings.clone();
        self.update_settings(move |stored| {
            *stored = settings;
            Ok(())
        })
        .await?;
        Ok(())
    }

    pub async fn update_settings(
        &self,
        change: impl FnOnce(&mut LocalSettings) -> anyhow::Result<()> + Send + 'static,
    ) -> anyhow::Result<LocalSettings> {
        let settings = self
            .write_exclusively(async move |mut db| {
                let mut transaction = immediate_transaction(&mut db).await?;
                let previous = load_settings_tx(&mut transaction).await?;
                let mut settings = previous.clone();
                change(&mut settings)?;
                save_settings_tx(&mut transaction, &previous, &settings).await?;
                transaction.commit().await?;
                Ok(settings)
            })
            .await?;
        self.changes.send_replace(());
        Ok(settings)
    }
}

fn validate_harness(id: &str, harness: &Harness) -> anyhow::Result<()> {
    validate_harness_id(id)?;
    ensure!(
        !harness.command.trim().is_empty(),
        t!(HARNESS_COMMAND_EMPTY).to_string()
    );
    Ok(())
}

pub(crate) fn nullable_text(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}
