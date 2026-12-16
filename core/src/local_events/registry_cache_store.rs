use std::collections::BTreeMap;

use anyhow::anyhow;

use super::database::{LocalEventStore, now_ms};
use crate::acp_registry::CachedRegistryAgent;

impl LocalEventStore {
    pub async fn replace_registry_cache(
        &self,
        agents: Vec<CachedRegistryAgent>,
    ) -> anyhow::Result<i64> {
        let _guard = self.writer.lock().await;
        let connection = self.connection().await?;
        let synced_at_ms = replace_registry_cache_tx(connection, agents).await?;
        self.changes.send_replace(());
        Ok(synced_at_ms)
    }

    pub async fn list_registry_cache(&self) -> anyhow::Result<Vec<CachedRegistryAgent>> {
        let guard = self.config_read_connection().await?;
        let connection = guard
            .as_ref()
            .ok_or_else(|| anyhow!("database connection unavailable"))?;
        let mut by_id = BTreeMap::new();
        let mut rows = connection
            .query(
                "SELECT agent_id, name, version, description, repository, website,
                        binary_cmd, npx_package, uvx_package, synced_at_ms
                 FROM acp_registry_agents ORDER BY agent_id ASC",
                (),
            )
            .await?;
        while let Some(row) = rows.next().await? {
            let id: String = row.get(0)?;
            let name: String = row.get(1)?;
            let version: String = row.get(2)?;
            let description: String = row.get(3)?;
            let repository = optional_text(&row, 4)?;
            let website = optional_text(&row, 5)?;
            let binary_cmd = optional_text(&row, 6)?;
            let npx_package = optional_text(&row, 7)?;
            let uvx_package = optional_text(&row, 8)?;
            let synced_at_ms: i64 = row.get(9)?;
            by_id.insert(
                id.clone(),
                CachedRegistryAgent {
                    id,
                    name,
                    version,
                    description,
                    repository,
                    website,
                    binary_cmd,
                    binary_args: Vec::new(),
                    npx_package,
                    npx_args: Vec::new(),
                    uvx_package,
                    uvx_args: Vec::new(),
                    synced_at_ms,
                },
            );
        }
        drop(rows);

        let mut arg_rows = connection
            .query(
                "SELECT agent_id, distribution_kind, value
                 FROM acp_registry_agent_args
                 ORDER BY agent_id ASC, distribution_kind ASC, position ASC",
                (),
            )
            .await?;
        while let Some(row) = arg_rows.next().await? {
            let id: String = row.get(0)?;
            let kind: String = row.get(1)?;
            let value: String = row.get(2)?;
            if let Some(agent) = by_id.get_mut(&id) {
                match kind.as_str() {
                    "binary" => agent.binary_args.push(value),
                    "npx" => agent.npx_args.push(value),
                    "uvx" => agent.uvx_args.push(value),
                    _ => {}
                }
            }
        }
        Ok(by_id.into_values().collect())
    }
}

fn optional_text(row: &turso::Row, index: usize) -> anyhow::Result<Option<String>> {
    match row.get_value(index)? {
        turso::Value::Null => Ok(None),
        turso::Value::Text(value) => Ok(Some(value)),
        _ => Err(anyhow!("unexpected non-text column value")),
    }
}

fn nullable_text(value: Option<&str>) -> turso::Value {
    match value.map(str::trim).filter(|text| !text.is_empty()) {
        Some(text) => turso::Value::Text(text.to_owned()),
        None => turso::Value::Null,
    }
}

fn replace_registry_cache_tx(
    mut connection: turso::Connection,
    agents: Vec<CachedRegistryAgent>,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = anyhow::Result<i64>> + Send>> {
    Box::pin(async move {
        connection.set_transaction_behavior(turso::transaction::TransactionBehavior::Immediate);
        let transaction = connection.transaction().await?;
        let synced_at_ms = now_ms()?;
        transaction
            .execute("DELETE FROM acp_registry_agents", ())
            .await?;
        for agent in agents {
            transaction
                .execute(
                    "INSERT INTO acp_registry_agents (
                        agent_id, name, version, description, repository, website,
                        binary_cmd, npx_package, uvx_package, synced_at_ms
                     ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                    turso::params![
                        agent.id.clone(),
                        agent.name,
                        agent.version,
                        agent.description,
                        nullable_text(agent.repository.as_deref()),
                        nullable_text(agent.website.as_deref()),
                        nullable_text(agent.binary_cmd.as_deref()),
                        nullable_text(agent.npx_package.as_deref()),
                        nullable_text(agent.uvx_package.as_deref()),
                        synced_at_ms
                    ],
                )
                .await?;
            insert_args(&transaction, &agent.id, "binary", &agent.binary_args).await?;
            insert_args(&transaction, &agent.id, "npx", &agent.npx_args).await?;
            insert_args(&transaction, &agent.id, "uvx", &agent.uvx_args).await?;
        }
        transaction.commit().await?;
        Ok(synced_at_ms)
    })
}

async fn insert_args(
    transaction: &turso::Connection,
    agent_id: &str,
    kind: &str,
    args: &[String],
) -> anyhow::Result<()> {
    for (index, value) in args.iter().enumerate() {
        transaction
            .execute(
                "INSERT INTO acp_registry_agent_args (agent_id, distribution_kind, position, value)
                 VALUES (?1, ?2, ?3, ?4)",
                turso::params![
                    agent_id.to_owned(),
                    kind.to_owned(),
                    index as i64,
                    value.clone()
                ],
            )
            .await?;
    }
    Ok(())
}
