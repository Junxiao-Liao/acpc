use std::collections::BTreeMap;

use acpc_protocol::capabilities::HarnessLoginConfig;
use anyhow::{anyhow, ensure};

use super::database::{LocalEventStore, now_ms};
use crate::registry::{
    FusionProfile, HandoffPolicy, Harness, DelegationPolicy, LocalSettings, Registry, TierMode,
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
        let guard = self.config_read_connection().await?;
        let connection = guard
            .as_ref()
            .ok_or_else(|| anyhow!("database connection unavailable"))?;
        let mut harnesses = BTreeMap::new();
        let mut rows = connection
            .query(
                "SELECT harness_id, command, consumer_subscription, login_command, default_model FROM harnesses ORDER BY harness_id ASC",
                (),
            )
            .await?;
        while let Some(row) = rows.next().await? {
            let id: String = row.get(0)?;
            let command: String = row.get(1)?;
            let consumer_flag: i64 = row.get(2)?;
            let login_command = optional_text(&row, 3)?;
            let default_model = optional_text(&row, 4)?;
            let login = login_command.map(|command| HarnessLoginConfig {
                command,
                args: Vec::new(),
            });
            harnesses.insert(
                id,
                Harness {
                    command,
                    args: Vec::new(),
                    env: BTreeMap::new(),
                    login,
                    consumer_subscription: consumer_flag != 0,
                    default_model,
                },
            );
        }
        drop(rows);

        let mut arg_rows = connection
            .query(
                "SELECT harness_id, value FROM harness_args ORDER BY harness_id ASC, position ASC",
                (),
            )
            .await?;
        while let Some(row) = arg_rows.next().await? {
            let id: String = row.get(0)?;
            let value: String = row.get(1)?;
            if let Some(harness) = harnesses.get_mut(&id) {
                harness.args.push(value);
            }
        }
        drop(arg_rows);

        let mut env_rows = connection
            .query(
                "SELECT harness_id, env_key, env_value FROM harness_env ORDER BY harness_id ASC, env_key ASC",
                (),
            )
            .await?;
        while let Some(row) = env_rows.next().await? {
            let id: String = row.get(0)?;
            let key: String = row.get(1)?;
            let value: String = row.get(2)?;
            if let Some(harness) = harnesses.get_mut(&id) {
                harness.env.insert(key, value);
            }
        }
        drop(env_rows);

        let mut login_arg_rows = connection
            .query(
                "SELECT harness_id, value FROM harness_login_args ORDER BY harness_id ASC, position ASC",
                (),
            )
            .await?;
        while let Some(row) = login_arg_rows.next().await? {
            let id: String = row.get(0)?;
            let value: String = row.get(1)?;
            if let Some(harness) = harnesses.get_mut(&id)
                && let Some(login) = harness.login.as_mut()
            {
                login.args.push(value);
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
        let connection = self.connection().await?;
        upsert_harness_tx(connection, id.to_owned(), harness.clone()).await?;
        self.changes.send_replace(());
        Ok(())
    }

    pub async fn delete_harness(&self, id: &str) -> anyhow::Result<bool> {
        let _guard = self.writer.lock().await;
        let connection = self.connection().await?;
        let deleted = delete_harness_tx(connection, id.to_owned()).await?;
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
        let connection = self.connection().await?;
        let timestamp = now_ms()?;
        let updated = connection
            .execute(
                "UPDATE harnesses SET default_model = ?1, updated_at_ms = ?2 WHERE harness_id = ?3",
                turso::params![nullable_text(model_id), timestamp, id.to_owned()],
            )
            .await?;
        if updated > 0 {
            self.changes.send_replace(());
        }
        Ok(updated > 0)
    }

    pub async fn load_prompt_history(&self, cwd: &str, limit: usize) -> anyhow::Result<Vec<String>> {
        let guard = self.config_read_connection().await?;
        let connection = guard
            .as_ref()
            .ok_or_else(|| anyhow!("database connection unavailable"))?;
        let mut rows = connection
            .query(
                "SELECT prompt FROM prompt_history WHERE cwd = ?1 ORDER BY created_at_ms DESC, rowid DESC LIMIT ?2",
                turso::params![cwd.to_owned(), limit as i64],
            )
            .await?;
        let mut prompts = Vec::new();
        while let Some(row) = rows.next().await? {
            prompts.push(row.get::<String>(0)?);
        }
        prompts.reverse();
        Ok(prompts)
    }

    pub async fn append_prompt_history(&self, cwd: &str, prompt: &str) -> anyhow::Result<()> {
        let trimmed = prompt.trim();
        if trimmed.is_empty() {
            return Ok(());
        }
        let _guard = self.writer.lock().await;
        let connection = self.connection().await?;
        let mut rows = connection
            .query(
                "SELECT prompt FROM prompt_history WHERE cwd = ?1 ORDER BY created_at_ms DESC, rowid DESC LIMIT 1",
                turso::params![cwd.to_owned()],
            )
            .await?;
        if let Some(row) = rows.next().await? {
            let last: String = row.get(0)?;
            if last == prompt {
                return Ok(());
            }
        }
        connection
            .execute(
                "INSERT INTO prompt_history (cwd, prompt, created_at_ms) VALUES (?1, ?2, ?3)",
                turso::params![cwd.to_owned(), prompt.to_owned(), now_ms()?],
            )
            .await?;
        connection
            .execute(
                "DELETE FROM prompt_history WHERE cwd = ?1 AND rowid NOT IN (SELECT rowid FROM prompt_history WHERE cwd = ?1 ORDER BY created_at_ms DESC, rowid DESC LIMIT 200)",
                turso::params![cwd.to_owned()],
            )
            .await?;
        Ok(())
    }

    pub async fn load_settings(&self) -> anyhow::Result<LocalSettings> {
        let guard = self.config_read_connection().await?;
        let connection = guard
            .as_ref()
            .ok_or_else(|| anyhow!("database connection unavailable"))?;
        let mut rows = connection
            .query(
                "SELECT tier_mode, lead_harness_id, lead_model_id, middle_harness_id, middle_model_id,
                        worker_harness_id, worker_model_id, allow_automated_workers, layering_policy,
                        theme, approval_mode, handoff_summarize_harness_id, handoff_minimum_events,
                        bridge_origin, bridge_enabled
                 FROM local_settings WHERE id = 1",
                (),
            )
            .await?;
        let mut settings = if let Some(row) = rows.next().await? {
            let mode_text: String = row.get(0)?;
            let tier_mode = TierMode::parse(&mode_text)
                .ok_or_else(|| anyhow!("stored tier mode is invalid"))?;
            let lead_harness = optional_text(&row, 1)?;
            let lead_model = optional_text(&row, 2)?;
            let middle_harness = optional_text(&row, 3)?;
            let middle_model = optional_text(&row, 4)?;
            let worker_harness = optional_text(&row, 5)?;
            let worker_model = optional_text(&row, 6)?;
            let allow_flag: i64 = row.get(7)?;
            let policy_text: String = row.get(8)?;
            let delegation_policy = DelegationPolicy::parse(&policy_text)
                .ok_or_else(|| anyhow!("stored delegation policy is invalid"))?;
            let theme = optional_text(&row, 9)?.unwrap_or_else(|| "auto".to_owned());
            let approval_mode = optional_text(&row, 10)?.unwrap_or_else(|| "manual".to_owned());
            let handoff_harness = optional_text(&row, 11)?;
            let handoff_min: i64 = row.get(12)?;
            let bridge_origin = optional_text(&row, 13)?;
            let bridge_flag: i64 = row.get(14)?;
            let handoff = handoff_harness.map(|summarize_with| HandoffPolicy {
                summarize_with,
                minimum_events: u64::try_from(handoff_min).unwrap_or(0),
            });
            LocalSettings {
                tier_mode,
                lead_harness,
                lead_model,
                middle_harness,
                middle_model,
                worker_harness,
                worker_model,
                allow_automated_workers: allow_flag != 0,
                delegation_policy,
                theme,
                approval_mode,
                handoff,
                additional_directories: Vec::new(),
                bridge_origin,
                bridge_enabled: bridge_flag != 0,
            }
        } else {
            LocalSettings::default()
        };
        drop(rows);

        let mut dir_rows = connection
            .query(
                "SELECT path FROM additional_directories ORDER BY position ASC",
                (),
            )
            .await?;
        while let Some(row) = dir_rows.next().await? {
            settings.additional_directories.push(row.get(0)?);
        }
        Ok(settings)
    }

    pub async fn save_settings(&self, settings: &LocalSettings) -> anyhow::Result<()> {
        let _guard = self.writer.lock().await;
        let connection = self.connection().await?;
        save_settings_tx(connection, settings.clone()).await?;
        self.changes.send_replace(());
        Ok(())
    }

    pub async fn list_profiles(&self) -> anyhow::Result<Vec<FusionProfile>> {
        let guard = self.read_connection().await?;
        let connection = guard
            .as_ref()
            .ok_or_else(|| anyhow!("database connection unavailable"))?;
        let mut rows = connection
            .query(
                "SELECT profile_name, tier_mode, lead_harness_id, lead_model_id,
                        middle_harness_id, middle_model_id, worker_harness_id, worker_model_id,
                        layering_policy
                 FROM fusion_profiles ORDER BY profile_name ASC",
                (),
            )
            .await?;
        let mut profiles = Vec::new();
        while let Some(row) = rows.next().await? {
            let name: String = row.get(0)?;
            let mode_text: String = row.get(1)?;
            let lead_harness: String = row.get(2)?;
            profiles.push(FusionProfile {
                name,
                tier_mode: TierMode::parse(&mode_text)
                    .ok_or_else(|| anyhow!("stored profile tier mode is invalid"))?,
                lead_harness,
                lead_model: optional_text(&row, 3)?,
                middle_harness: optional_text(&row, 4)?,
                middle_model: optional_text(&row, 5)?,
                worker_harness: optional_text(&row, 6)?,
                worker_model: optional_text(&row, 7)?,
                delegation_policy: DelegationPolicy::parse(&row.get::<String>(8)?)
                    .ok_or_else(|| anyhow!("stored profile delegation policy is invalid"))?,
            });
        }
        Ok(profiles)
    }

    pub async fn save_profile(&self, profile: &FusionProfile) -> anyhow::Result<()> {
        validate_profile_name(&profile.name)?;
        let _guard = self.writer.lock().await;
        let connection = self.connection().await?;
        connection
            .execute(
                "INSERT INTO fusion_profiles (
                    profile_name, tier_mode, lead_harness_id, lead_model_id,
                    middle_harness_id, middle_model_id, worker_harness_id, worker_model_id,
                    layering_policy
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
                 ON CONFLICT(profile_name) DO UPDATE SET
                    tier_mode = excluded.tier_mode,
                    lead_harness_id = excluded.lead_harness_id,
                    lead_model_id = excluded.lead_model_id,
                    middle_harness_id = excluded.middle_harness_id,
                    middle_model_id = excluded.middle_model_id,
                    worker_harness_id = excluded.worker_harness_id,
                    worker_model_id = excluded.worker_model_id,
                    layering_policy = excluded.layering_policy",
                turso::params![
                    profile.name.trim().to_owned(),
                    profile.tier_mode.as_str().to_owned(),
                    profile.lead_harness.clone(),
                    nullable_text(profile.lead_model.as_deref()),
                    nullable_text(profile.middle_harness.as_deref()),
                    nullable_text(profile.middle_model.as_deref()),
                    nullable_text(profile.worker_harness.as_deref()),
                    nullable_text(profile.worker_model.as_deref()),
                    profile.delegation_policy.as_str().to_owned()
                ],
            )
            .await?;
        self.changes.send_replace(());
        Ok(())
    }

    pub async fn delete_profile(&self, name: &str) -> anyhow::Result<bool> {
        let _guard = self.writer.lock().await;
        let connection = self.connection().await?;
        let deleted = connection
            .execute(
                "DELETE FROM fusion_profiles WHERE profile_name = ?1",
                turso::params![name.to_owned()],
            )
            .await?;
        if deleted > 0 {
            self.changes.send_replace(());
        }
        Ok(deleted > 0)
    }
}

pub(crate) fn optional_text(row: &turso::Row, index: usize) -> anyhow::Result<Option<String>> {
    match row.get_value(index)? {
        turso::Value::Null => Ok(None),
        turso::Value::Text(value) => Ok(Some(value)),
        _ => Err(anyhow!("unexpected non-text column value")),
    }
}

pub(crate) fn nullable_text(value: Option<&str>) -> turso::Value {
    match value.map(str::trim).filter(|text| !text.is_empty()) {
        Some(text) => turso::Value::Text(text.to_owned()),
        None => turso::Value::Null,
    }
}

fn delete_harness_tx(
    mut connection: turso::Connection,
    id: String,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = anyhow::Result<u64>> + Send>> {
    Box::pin(async move {
        connection.set_transaction_behavior(turso::transaction::TransactionBehavior::Immediate);
        let transaction = connection.transaction().await?;
        transaction
            .execute(
                "UPDATE local_settings
                 SET lead_model_id = CASE WHEN lead_harness_id = ?1 THEN NULL ELSE lead_model_id END,
                     middle_model_id = CASE WHEN middle_harness_id = ?1 THEN NULL ELSE middle_model_id END,
                     worker_model_id = CASE WHEN worker_harness_id = ?1 THEN NULL ELSE worker_model_id END
                 WHERE id = 1",
                turso::params![id.clone()],
            )
            .await?;
        let deleted = transaction
            .execute(
                "DELETE FROM harnesses WHERE harness_id = ?1",
                turso::params![id],
            )
            .await?;
        transaction.commit().await?;
        Ok(deleted)
    })
}

fn upsert_harness_tx(
    mut connection: turso::Connection,
    id: String,
    harness: Harness,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = anyhow::Result<()>> + Send>> {
    Box::pin(async move {
        connection.set_transaction_behavior(turso::transaction::TransactionBehavior::Immediate);
        let transaction = connection.transaction().await?;
        let timestamp = now_ms()?;
        let consumer_flag: i64 = i64::from(harness.consumer_subscription);
        let login_cmd = harness
            .login
            .as_ref()
            .map(|login| login.command.trim())
            .filter(|cmd| !cmd.is_empty())
            .map(str::to_owned);
        transaction
            .execute(
                "INSERT INTO harnesses (harness_id, command, consumer_subscription, login_command, default_model, created_at_ms, updated_at_ms)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                 ON CONFLICT(harness_id) DO UPDATE SET
                    command = excluded.command,
                    consumer_subscription = excluded.consumer_subscription,
                    login_command = excluded.login_command,
                    default_model = excluded.default_model,
                    updated_at_ms = excluded.updated_at_ms",
                turso::params![
                    id.clone(),
                    harness.command.trim().to_owned(),
                    consumer_flag,
                    nullable_text(login_cmd.as_deref()),
                    nullable_text(harness.default_model.as_deref()),
                    timestamp,
                    timestamp
                ],
            )
            .await?;
        transaction
            .execute(
                "DELETE FROM harness_args WHERE harness_id = ?1",
                turso::params![id.clone()],
            )
            .await?;
        for (index, arg) in harness.args.iter().enumerate() {
            transaction
                .execute(
                    "INSERT INTO harness_args (harness_id, position, value) VALUES (?1, ?2, ?3)",
                    turso::params![id.clone(), index as i64, arg.clone()],
                )
                .await?;
        }
        transaction
            .execute(
                "DELETE FROM harness_env WHERE harness_id = ?1",
                turso::params![id.clone()],
            )
            .await?;
        for (key, value) in &harness.env {
            ensure!(
                !key.trim().is_empty(),
                "environment variable key must not be empty"
            );
            transaction
                .execute(
                    "INSERT INTO harness_env (harness_id, env_key, env_value) VALUES (?1, ?2, ?3)",
                    turso::params![id.clone(), key.clone(), value.clone()],
                )
                .await?;
        }
        transaction
            .execute(
                "DELETE FROM harness_login_args WHERE harness_id = ?1",
                turso::params![id.clone()],
            )
            .await?;
        if let Some(login) = harness.login.as_ref().filter(|_| login_cmd.is_some()) {
            for (index, arg) in login.args.iter().enumerate() {
                transaction
                    .execute(
                        "INSERT INTO harness_login_args (harness_id, position, value) VALUES (?1, ?2, ?3)",
                        turso::params![id.clone(), index as i64, arg.clone()],
                    )
                    .await?;
            }
        }
        transaction
            .execute(
                "UPDATE local_settings SET lead_harness_id = ?1 WHERE id = 1 AND lead_harness_id IS NULL",
                turso::params![id],
            )
            .await?;
        transaction.commit().await?;
        Ok(())
    })
}

fn save_settings_tx(
    mut connection: turso::Connection,
    settings: LocalSettings,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = anyhow::Result<()>> + Send>> {
    Box::pin(async move {
        connection.set_transaction_behavior(turso::transaction::TransactionBehavior::Immediate);
        let transaction = connection.transaction().await?;
        let handoff_harness = settings
            .handoff
            .as_ref()
            .map(|policy| policy.summarize_with.as_str());
        let handoff_min = settings
            .handoff
            .as_ref()
            .and_then(|policy| i64::try_from(policy.minimum_events).ok())
            .unwrap_or(0);
        transaction
            .execute(
                "INSERT INTO local_settings (
                    id, tier_mode, lead_harness_id, lead_model_id,
                    middle_harness_id, middle_model_id,
                    worker_harness_id, worker_model_id,
                    allow_automated_workers, layering_policy, theme, approval_mode,
                    handoff_summarize_harness_id, handoff_minimum_events,
                    bridge_origin, bridge_enabled
                 ) VALUES (1, ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)
                 ON CONFLICT(id) DO UPDATE SET
                    tier_mode = excluded.tier_mode,
                    lead_harness_id = excluded.lead_harness_id,
                    lead_model_id = excluded.lead_model_id,
                    middle_harness_id = excluded.middle_harness_id,
                    middle_model_id = excluded.middle_model_id,
                    worker_harness_id = excluded.worker_harness_id,
                    worker_model_id = excluded.worker_model_id,
                    allow_automated_workers = excluded.allow_automated_workers,
                    layering_policy = excluded.layering_policy,
                    theme = excluded.theme,
                    approval_mode = excluded.approval_mode,
                    handoff_summarize_harness_id = excluded.handoff_summarize_harness_id,
                    handoff_minimum_events = excluded.handoff_minimum_events,
                    bridge_origin = excluded.bridge_origin,
                    bridge_enabled = excluded.bridge_enabled",
                turso::params![
                    settings.tier_mode.as_str().to_owned(),
                    nullable_text(settings.lead_harness.as_deref()),
                    nullable_text(settings.lead_model.as_deref()),
                    nullable_text(settings.middle_harness.as_deref()),
                    nullable_text(settings.middle_model.as_deref()),
                    nullable_text(settings.worker_harness.as_deref()),
                    nullable_text(settings.worker_model.as_deref()),
                    i64::from(settings.allow_automated_workers),
                    settings.delegation_policy.as_str().to_owned(),
                    settings.theme.trim().to_owned(),
                    settings.approval_mode.trim().to_owned(),
                    nullable_text(handoff_harness),
                    handoff_min,
                    nullable_text(settings.bridge_origin.as_deref()),
                    i64::from(settings.bridge_enabled)
                ],
            )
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
                transaction
                    .execute(
                        "INSERT INTO tier_model_preferences (tier, harness_id, model_id, updated_at_ms)
                         VALUES (?1, ?2, ?3, ?4)
                         ON CONFLICT(tier, harness_id) DO UPDATE SET
                            model_id = excluded.model_id,
                            updated_at_ms = excluded.updated_at_ms",
                        turso::params![
                            tier.to_owned(),
                            harness.to_owned(),
                            model.to_owned(),
                            now_ms()?
                        ],
                    )
                    .await?;
            } else if let Some(harness) = harness {
                transaction
                    .execute(
                        "DELETE FROM tier_model_preferences WHERE tier = ?1 AND harness_id = ?2",
                        turso::params![tier.to_owned(), harness.to_owned()],
                    )
                    .await?;
            }
        }
        transaction
            .execute("DELETE FROM additional_directories", ())
            .await?;
        for (index, dir) in settings.additional_directories.iter().enumerate() {
            let trimmed = dir.trim();
            if !trimmed.is_empty() {
                transaction
                    .execute(
                        "INSERT OR IGNORE INTO additional_directories (position, path) VALUES (?1, ?2)",
                        turso::params![index as i64, trimmed.to_owned()],
                    )
                    .await?;
            }
        }
        transaction.commit().await?;
        Ok(())
    })
}
