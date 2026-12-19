use anyhow::{anyhow, ensure};

use acpc_protocol::orchestration::Tier;

use super::config_store::{TierPreferenceValues, nullable_text};
use super::database::{LocalEventStore, now_ms};

impl LocalEventStore {
    pub async fn list_all_model_efforts(
        &self,
    ) -> anyhow::Result<
        std::collections::BTreeMap<String, std::collections::BTreeMap<String, String>>,
    > {
        let guard = self.config_read_connection().await?;
        let connection = guard
            .as_ref()
            .ok_or_else(|| anyhow!("database connection unavailable"))?;
        let mut rows = connection
            .query(
                "SELECT harness_id, model_id, thought_level FROM harness_model_effort ORDER BY harness_id ASC, model_id ASC",
                (),
            )
            .await?;
        let mut by_harness = std::collections::BTreeMap::new();
        while let Some(row) = rows.next().await? {
            let harness_id: String = row.get(0)?;
            let model_id: String = row.get(1)?;
            let thought_level: String = row.get(2)?;
            by_harness
                .entry(harness_id)
                .or_insert_with(std::collections::BTreeMap::new)
                .insert(model_id, thought_level);
        }
        Ok(by_harness)
    }

    pub async fn get_model_effort(
        &self,
        harness_id: &str,
        model_id: &str,
    ) -> anyhow::Result<Option<String>> {
        let guard = self.config_read_connection().await?;
        let connection = guard
            .as_ref()
            .ok_or_else(|| anyhow!("database connection unavailable"))?;
        let mut rows = connection
            .query(
                "SELECT thought_level FROM harness_model_effort WHERE harness_id = ?1 AND model_id = ?2",
                turso::params![harness_id.to_owned(), model_id.to_owned()],
            )
            .await?;
        let Some(row) = rows.next().await? else {
            return Ok(None);
        };
        let thought_level: String = row.get(0)?;
        Ok((!thought_level.is_empty()).then_some(thought_level))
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
        let mut connection = self.connection().await?;
        connection.set_transaction_behavior(turso::transaction::TransactionBehavior::Immediate);
        let transaction = connection.transaction().await?;
        transaction
            .execute(
                "INSERT INTO harness_model_effort (harness_id, model_id, thought_level, updated_at_ms)
                 VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(harness_id, model_id) DO UPDATE SET
                    thought_level = excluded.thought_level,
                    updated_at_ms = excluded.updated_at_ms",
                turso::params![
                    harness_id.trim().to_owned(),
                    model_id.trim().to_owned(),
                    thought_level.trim().to_owned(),
                    now_ms()?
                ],
            )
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
        let guard = self.config_read_connection().await?;
        let connection = guard
            .as_ref()
            .ok_or_else(|| anyhow!("database connection unavailable"))?;
        let mut rows = connection
            .query(
                "SELECT model_id, updated_at_ms FROM tier_model_preferences WHERE tier = ?1 AND harness_id = ?2",
                turso::params![tier.as_str().to_owned(), harness_id.to_owned()],
            )
            .await?;
        let mut model_id = None;
        let mut revision = 0_i64;
        if let Some(row) = rows.next().await? {
            model_id = Some(row.get::<String>(0)?);
            revision = revision.max(row.get::<i64>(1)?);
        }
        drop(rows);
        let mut effort = None;
        if let Some(model) = model_id.as_deref() {
            let mut rows = connection
                .query(
                    "SELECT thought_level, updated_at_ms FROM tier_model_effort WHERE tier = ?1 AND harness_id = ?2 AND model_id = ?3",
                    turso::params![tier.as_str().to_owned(), harness_id.to_owned(), model.to_owned()],
                )
                .await?;
            if let Some(row) = rows.next().await? {
                effort = Some(row.get::<String>(0)?);
                revision = revision.max(row.get::<i64>(1)?);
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
        let guard = self.config_read_connection().await?;
        let connection = guard
            .as_ref()
            .ok_or_else(|| anyhow!("database connection unavailable"))?;
        let mut rows = connection
            .query(
                "SELECT thought_level FROM tier_model_effort WHERE tier = ?1 AND harness_id = ?2 AND model_id = ?3",
                turso::params![
                    tier.as_str().to_owned(),
                    harness_id.to_owned(),
                    model_id.to_owned()
                ],
            )
            .await?;
        let Some(row) = rows.next().await? else {
            return Ok(None);
        };
        Ok(Some(row.get::<String>(0)?))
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
        let connection = self.connection().await?;
        connection
            .execute(
                "INSERT INTO tier_model_effort (tier, harness_id, model_id, thought_level, updated_at_ms)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(tier, harness_id, model_id) DO UPDATE SET
                    thought_level = excluded.thought_level,
                    updated_at_ms = excluded.updated_at_ms",
                turso::params![
                    tier.as_str().to_owned(),
                    harness_id.trim().to_owned(),
                    model_id.trim().to_owned(),
                    thought_level.trim().to_owned(),
                    now_ms()?
                ],
            )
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
        let mut connection = self.connection().await?;
        connection.set_transaction_behavior(turso::transaction::TransactionBehavior::Immediate);
        let transaction = connection.transaction().await?;
        let mut rows = transaction
            .query(
                "SELECT COALESCE(MAX(updated_at_ms), 0) FROM tier_model_preferences WHERE tier = ?1 AND harness_id = ?2",
                turso::params![tier.as_str().to_owned(), harness_id.to_owned()],
            )
            .await?;
        let mut current_revision = rows
            .next()
            .await?
            .map(|row| row.get::<i64>(0))
            .transpose()?
            .unwrap_or(0);
        drop(rows);
        let mut rows = transaction
            .query(
                "SELECT COALESCE(MAX(updated_at_ms), 0) FROM tier_model_effort WHERE tier = ?1 AND harness_id = ?2",
                turso::params![tier.as_str().to_owned(), harness_id.to_owned()],
            )
            .await?;
        if let Some(row) = rows.next().await? {
            current_revision = current_revision.max(row.get::<i64>(0)?);
        }
        drop(rows);
        if let Some(expected) = expected_revision {
            ensure!(
                expected == current_revision,
                "tier preferences changed concurrently; reload and retry"
            );
        }
        let timestamp = now_ms()?;
        if let Some(model) = model_id.as_deref() {
            transaction
                .execute(
                    "INSERT INTO tier_model_preferences (tier, harness_id, model_id, updated_at_ms)
                     VALUES (?1, ?2, ?3, ?4)
                     ON CONFLICT(tier, harness_id) DO UPDATE SET
                        model_id = excluded.model_id,
                        updated_at_ms = excluded.updated_at_ms",
                    turso::params![
                        tier.as_str().to_owned(),
                        harness_id.to_owned(),
                        model.to_owned(),
                        timestamp
                    ],
                )
                .await?;
            if let Some(level) = effort.as_deref() {
                transaction
                    .execute(
                        "INSERT INTO tier_model_effort (tier, harness_id, model_id, thought_level, updated_at_ms)
                         VALUES (?1, ?2, ?3, ?4, ?5)
                         ON CONFLICT(tier, harness_id, model_id) DO UPDATE SET
                            thought_level = excluded.thought_level,
                            updated_at_ms = excluded.updated_at_ms",
                        turso::params![
                            tier.as_str().to_owned(),
                            harness_id.to_owned(),
                            model.to_owned(),
                            level.to_owned(),
                            timestamp
                        ],
                    )
                    .await?;
                transaction
                    .execute(
                        "INSERT INTO harness_model_effort (harness_id, model_id, thought_level, updated_at_ms)
                         VALUES (?1, ?2, ?3, ?4)
                         ON CONFLICT(harness_id, model_id) DO UPDATE SET
                            thought_level = excluded.thought_level,
                            updated_at_ms = excluded.updated_at_ms",
                        turso::params![
                            harness_id.to_owned(),
                            model.to_owned(),
                            level.to_owned(),
                            timestamp
                        ],
                    )
                    .await?;
            }
        } else {
            transaction
                .execute(
                    "DELETE FROM tier_model_preferences WHERE tier = ?1 AND harness_id = ?2",
                    turso::params![tier.as_str().to_owned(), harness_id.to_owned()],
                )
                .await?;
            transaction
                .execute(
                    "DELETE FROM tier_model_effort WHERE tier = ?1 AND harness_id = ?2",
                    turso::params![tier.as_str().to_owned(), harness_id.to_owned()],
                )
                .await?;
        }
        let column = match tier {
            Tier::Lead => "lead_model_id",
            Tier::Middle => "middle_model_id",
            Tier::Worker => "worker_model_id",
        };
        transaction
            .execute(
                format!("UPDATE local_settings SET {column} = ?1 WHERE id = 1"),
                turso::params![nullable_text(model_id.as_deref())],
            )
            .await?;
        transaction.commit().await?;
        self.changes.send_replace(());
        Ok(TierPreferenceValues {
            model_id,
            effort,
            revision: timestamp,
        })
    }
}
