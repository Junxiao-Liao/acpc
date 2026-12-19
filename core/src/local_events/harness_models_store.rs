use std::collections::BTreeMap;

use acpc_protocol::capabilities::{SessionConfigChoice, SessionModel};
use anyhow::{anyhow, ensure};

use super::database::{LocalEventStore, now_ms};

impl LocalEventStore {
    pub async fn list_harness_models(&self, harness_id: &str) -> anyhow::Result<Vec<SessionModel>> {
        let guard = self.config_read_connection().await?;
        let connection = guard
            .as_ref()
            .ok_or_else(|| anyhow!("database connection unavailable"))?;
        let mut rows = connection
            .query(
                "SELECT model_id, name, description
                 FROM harness_models
                 WHERE harness_id = ?1
                 ORDER BY position ASC",
                turso::params![harness_id.to_owned()],
            )
            .await?;
        let mut models = Vec::new();
        while let Some(row) = rows.next().await? {
            let id: String = row.get(0)?;
            let name: String = row.get(1)?;
            let description = optional_text(&row, 2)?;
            models.push(SessionModel {
                id,
                name,
                description,
            });
        }
        Ok(models)
    }

    pub async fn list_all_harness_models(
        &self,
    ) -> anyhow::Result<BTreeMap<String, Vec<SessionModel>>> {
        let guard = self.config_read_connection().await?;
        let connection = guard
            .as_ref()
            .ok_or_else(|| anyhow!("database connection unavailable"))?;
        let mut rows = connection
            .query(
                "SELECT harness_id, model_id, name, description
                 FROM harness_models
                 ORDER BY harness_id ASC, position ASC",
                (),
            )
            .await?;
        let mut by_harness: BTreeMap<String, Vec<SessionModel>> = BTreeMap::new();
        while let Some(row) = rows.next().await? {
            let harness_id: String = row.get(0)?;
            let id: String = row.get(1)?;
            let name: String = row.get(2)?;
            let description = optional_text(&row, 3)?;
            by_harness
                .entry(harness_id)
                .or_default()
                .push(SessionModel {
                    id,
                    name,
                    description,
                });
        }
        Ok(by_harness)
    }

    pub async fn replace_harness_models(
        &self,
        harness_id: &str,
        models: Vec<SessionModel>,
    ) -> anyhow::Result<()> {
        let _guard = self.writer.lock().await;
        let connection = self.connection().await?;
        replace_harness_models_tx(connection, harness_id.to_owned(), models).await?;
        self.changes.send_replace(());
        Ok(())
    }
    pub async fn list_all_harness_effort_options(
        &self,
    ) -> anyhow::Result<BTreeMap<String, Vec<SessionConfigChoice>>> {
        let guard = self.config_read_connection().await?;
        let connection = guard
            .as_ref()
            .ok_or_else(|| anyhow!("database connection unavailable"))?;
        let mut rows = connection
            .query(
                "SELECT harness_id, option_value, name, description, option_group
                 FROM harness_effort_options
                 ORDER BY harness_id ASC, position ASC",
                (),
            )
            .await?;
        let mut by_harness: BTreeMap<String, Vec<SessionConfigChoice>> = BTreeMap::new();
        while let Some(row) = rows.next().await? {
            let harness_id: String = row.get(0)?;
            let value: String = row.get(1)?;
            let name: String = row.get(2)?;
            let description = optional_text(&row, 3)?;
            let group = optional_text(&row, 4)?;
            by_harness
                .entry(harness_id)
                .or_default()
                .push(SessionConfigChoice {
                    value,
                    name,
                    description,
                    group,
                });
        }
        Ok(by_harness)
    }

    pub async fn replace_harness_effort_options(
        &self,
        harness_id: &str,
        options: Vec<SessionConfigChoice>,
    ) -> anyhow::Result<()> {
        let _guard = self.writer.lock().await;
        let connection = self.connection().await?;
        replace_harness_effort_options_tx(connection, harness_id.to_owned(), options).await?;
        self.changes.send_replace(());
        Ok(())
    }

    pub async fn list_harness_model_effort_options(
        &self,
        harness_id: &str,
        model_id: &str,
    ) -> anyhow::Result<Option<Vec<SessionConfigChoice>>> {
        let guard = self.config_read_connection().await?;
        let connection = guard
            .as_ref()
            .ok_or_else(|| anyhow!("database connection unavailable"))?;
        let mut rows = connection
            .query(
                "SELECT probed_at_ms FROM harness_model_effort_probes WHERE harness_id = ?1 AND model_id = ?2",
                turso::params![harness_id.to_owned(), model_id.to_owned()],
            )
            .await?;
        if rows.next().await?.is_none() {
            return Ok(None);
        }
        drop(rows);
        Ok(Some(
            query_model_effort_options(connection, harness_id, model_id).await?,
        ))
    }

    pub async fn list_all_harness_model_effort_options(
        &self,
    ) -> anyhow::Result<BTreeMap<String, BTreeMap<String, Vec<SessionConfigChoice>>>> {
        let guard = self.config_read_connection().await?;
        let connection = guard
            .as_ref()
            .ok_or_else(|| anyhow!("database connection unavailable"))?;
        let mut rows = connection
            .query(
                "SELECT harness_id, model_id FROM harness_model_effort_probes ORDER BY harness_id ASC, model_id ASC",
                (),
            )
            .await?;
        let mut keys = Vec::new();
        while let Some(row) = rows.next().await? {
            keys.push((row.get::<String>(0)?, row.get::<String>(1)?));
        }
        drop(rows);
        let mut by_harness = BTreeMap::new();
        for (harness_id, model_id) in keys {
            let options = query_model_effort_options(connection, &harness_id, &model_id).await?;
            by_harness
                .entry(harness_id)
                .or_insert_with(BTreeMap::new)
                .insert(model_id, options);
        }
        Ok(by_harness)
    }

    pub async fn replace_harness_model_effort_options(
        &self,
        harness_id: &str,
        model_id: &str,
        options: Vec<SessionConfigChoice>,
    ) -> anyhow::Result<()> {
        ensure!(
            !harness_id.trim().is_empty() && !model_id.trim().is_empty(),
            "model effort option keys must not be empty"
        );
        let _guard = self.writer.lock().await;
        let connection = self.connection().await?;
        replace_harness_model_effort_options_tx(
            connection,
            harness_id.trim().to_owned(),
            model_id.trim().to_owned(),
            options,
        )
        .await?;
        self.changes.send_replace(());
        Ok(())
    }
}

async fn query_model_effort_options(
    connection: &turso::Connection,
    harness_id: &str,
    model_id: &str,
) -> anyhow::Result<Vec<SessionConfigChoice>> {
    let mut rows = connection
        .query(
            "SELECT option_value, name, description, option_group
             FROM harness_model_effort_options
             WHERE harness_id = ?1 AND model_id = ?2
             ORDER BY position ASC",
            turso::params![harness_id.to_owned(), model_id.to_owned()],
        )
        .await?;
    let mut options = Vec::new();
    while let Some(row) = rows.next().await? {
        options.push(SessionConfigChoice {
            value: row.get(0)?,
            name: row.get(1)?,
            description: optional_text(&row, 2)?,
            group: optional_text(&row, 3)?,
        });
    }
    Ok(options)
}

fn replace_harness_model_effort_options_tx(
    mut connection: turso::Connection,
    harness_id: String,
    model_id: String,
    options: Vec<SessionConfigChoice>,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = anyhow::Result<()>> + Send>> {
    Box::pin(async move {
        connection.set_transaction_behavior(turso::transaction::TransactionBehavior::Immediate);
        let transaction = connection.transaction().await?;
        let mut exists = transaction
            .query(
                "SELECT 1 FROM harnesses WHERE harness_id = ?1",
                turso::params![harness_id.clone()],
            )
            .await?;
        let present = exists.next().await?.is_some();
        drop(exists);
        if !present {
            transaction.commit().await?;
            return Ok(());
        }
        transaction
            .execute(
                "DELETE FROM harness_model_effort_options WHERE harness_id = ?1 AND model_id = ?2",
                turso::params![harness_id.clone(), model_id.clone()],
            )
            .await?;
        for (index, option) in options.into_iter().enumerate() {
            let value = option.value.trim();
            if value.is_empty() {
                continue;
            }
            let name = if option.name.trim().is_empty() {
                value.to_owned()
            } else {
                option.name.trim().to_owned()
            };
            let description = optional_nullable(option.description.as_deref());
            let group = optional_nullable(option.group.as_deref());
            transaction
                .execute(
                    "INSERT OR REPLACE INTO harness_model_effort_options (harness_id, model_id, position, option_value, name, description, option_group)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                    turso::params![
                        harness_id.clone(),
                        model_id.clone(),
                        index as i64,
                        value.to_owned(),
                        name,
                        description,
                        group
                    ],
                )
                .await?;
        }
        transaction
            .execute(
                "INSERT INTO harness_model_effort_probes (harness_id, model_id, probed_at_ms)
                 VALUES (?1, ?2, ?3)
                 ON CONFLICT(harness_id, model_id) DO UPDATE SET probed_at_ms = excluded.probed_at_ms",
                turso::params![harness_id, model_id, now_ms()?],
            )
            .await?;
        transaction.commit().await?;
        Ok(())
    })
}

fn replace_harness_models_tx(
    mut connection: turso::Connection,
    harness_id: String,
    models: Vec<SessionModel>,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = anyhow::Result<()>> + Send>> {
    Box::pin(async move {
        connection.set_transaction_behavior(turso::transaction::TransactionBehavior::Immediate);
        let transaction = connection.transaction().await?;
        let mut exists = transaction
            .query(
                "SELECT 1 FROM harnesses WHERE harness_id = ?1",
                turso::params![harness_id.clone()],
            )
            .await?;
        let present = exists.next().await?.is_some();
        drop(exists);
        if !present {
            transaction.commit().await?;
            return Ok(());
        }
        transaction
            .execute(
                "DELETE FROM harness_models WHERE harness_id = ?1",
                turso::params![harness_id.clone()],
            )
            .await?;
        for (index, model) in models.into_iter().enumerate() {
            let id = model.id.trim();
            if id.is_empty() {
                continue;
            }
            let name = if model.name.trim().is_empty() {
                id.to_owned()
            } else {
                model.name.trim().to_owned()
            };
            let description = match model
                .description
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
            {
                Some(value) => turso::Value::Text(value.to_owned()),
                None => turso::Value::Null,
            };
            transaction
                .execute(
                    "INSERT OR REPLACE INTO harness_models (harness_id, position, model_id, name, description)
                     VALUES (?1, ?2, ?3, ?4, ?5)",
                    turso::params![harness_id.clone(), index as i64, id.to_owned(), name, description],
                )
                .await?;
        }
        transaction.commit().await?;
        Ok(())
    })
}

fn replace_harness_effort_options_tx(
    mut connection: turso::Connection,
    harness_id: String,
    options: Vec<SessionConfigChoice>,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = anyhow::Result<()>> + Send>> {
    Box::pin(async move {
        connection.set_transaction_behavior(turso::transaction::TransactionBehavior::Immediate);
        let transaction = connection.transaction().await?;
        let mut exists = transaction
            .query(
                "SELECT 1 FROM harnesses WHERE harness_id = ?1",
                turso::params![harness_id.clone()],
            )
            .await?;
        let present = exists.next().await?.is_some();
        drop(exists);
        if !present {
            transaction.commit().await?;
            return Ok(());
        }
        transaction
            .execute(
                "DELETE FROM harness_effort_options WHERE harness_id = ?1",
                turso::params![harness_id.clone()],
            )
            .await?;
        for (index, option) in options.into_iter().enumerate() {
            let value = option.value.trim();
            if value.is_empty() {
                continue;
            }
            let name = if option.name.trim().is_empty() {
                value.to_owned()
            } else {
                option.name.trim().to_owned()
            };
            let description = optional_nullable(option.description.as_deref());
            let group = optional_nullable(option.group.as_deref());
            transaction
                .execute(
                    "INSERT OR REPLACE INTO harness_effort_options (harness_id, position, option_value, name, description, option_group)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    turso::params![
                        harness_id.clone(),
                        index as i64,
                        value.to_owned(),
                        name,
                        description,
                        group
                    ],
                )
                .await?;
        }
        transaction.commit().await?;
        Ok(())
    })
}

fn optional_nullable(value: Option<&str>) -> turso::Value {
    match value.map(str::trim).filter(|value| !value.is_empty()) {
        Some(value) => turso::Value::Text(value.to_owned()),
        None => turso::Value::Null,
    }
}

fn optional_text(row: &turso::Row, index: usize) -> anyhow::Result<Option<String>> {
    match row.get_value(index)? {
        turso::Value::Null => Ok(None),
        turso::Value::Text(value) => Ok(Some(value)),
        _ => Err(anyhow!("unexpected non-text column value")),
    }
}
