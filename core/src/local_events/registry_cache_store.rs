use std::collections::BTreeMap;

use super::config_store::nullable_text;
use super::database::{LocalEventStore, immediate_transaction, now_ms};
use super::orm;
use crate::acp_registry::CachedRegistryAgent;

impl LocalEventStore {
    pub async fn replace_registry_cache(
        &self,
        agents: Vec<CachedRegistryAgent>,
    ) -> anyhow::Result<i64> {
        let _guard = self.writer.lock().await;
        let mut db = self.db();
        let synced_at_ms = replace_registry_cache_tx(&mut db, agents).await?;
        self.changes.send_replace(());
        Ok(synced_at_ms)
    }

    pub async fn list_registry_cache(&self) -> anyhow::Result<Vec<CachedRegistryAgent>> {
        let mut db = self.db();
        let mut by_id = BTreeMap::new();
        let rows = orm::AcpRegistryAgentRow::all()
            .order_by(orm::AcpRegistryAgentRow::fields().agent_id().asc())
            .exec(&mut db)
            .await?;
        for row in rows {
            by_id.insert(
                row.agent_id.clone(),
                CachedRegistryAgent {
                    id: row.agent_id,
                    name: row.name,
                    version: row.version,
                    description: row.description,
                    repository: row.repository,
                    website: row.website,
                    binary_cmd: row.binary_cmd,
                    binary_args: Vec::new(),
                    npx_package: row.npx_package,
                    npx_args: Vec::new(),
                    uvx_package: row.uvx_package,
                    uvx_args: Vec::new(),
                    synced_at_ms: row.synced_at_ms,
                },
            );
        }

        let arg_rows = orm::AcpRegistryAgentArgRow::all()
            .order_by((
                orm::AcpRegistryAgentArgRow::fields().agent_id().asc(),
                orm::AcpRegistryAgentArgRow::fields()
                    .distribution_kind()
                    .asc(),
                orm::AcpRegistryAgentArgRow::fields().position().asc(),
            ))
            .exec(&mut db)
            .await?;
        for row in arg_rows {
            if let Some(agent) = by_id.get_mut(&row.agent_id) {
                match row.distribution_kind.as_str() {
                    "binary" => agent.binary_args.push(row.value),
                    "npx" => agent.npx_args.push(row.value),
                    "uvx" => agent.uvx_args.push(row.value),
                    _ => {}
                }
            }
        }
        Ok(by_id.into_values().collect())
    }
}

async fn replace_registry_cache_tx(
    db: &mut toasty::Db,
    agents: Vec<CachedRegistryAgent>,
) -> anyhow::Result<i64> {
    let mut transaction = immediate_transaction(db).await?;
    let synced_at_ms = now_ms()?;
    orm::AcpRegistryAgentRow::all()
        .delete()
        .exec(&mut transaction)
        .await?;
    for agent in agents {
        orm::AcpRegistryAgentRow::create()
            .agent_id(agent.id.clone())
            .name(agent.name)
            .version(agent.version)
            .description(agent.description)
            .repository(nullable_text(agent.repository.as_deref()))
            .website(nullable_text(agent.website.as_deref()))
            .binary_cmd(nullable_text(agent.binary_cmd.as_deref()))
            .npx_package(nullable_text(agent.npx_package.as_deref()))
            .uvx_package(nullable_text(agent.uvx_package.as_deref()))
            .synced_at_ms(synced_at_ms)
            .exec(&mut transaction)
            .await?;
        insert_args(&mut transaction, &agent.id, "binary", &agent.binary_args).await?;
        insert_args(&mut transaction, &agent.id, "npx", &agent.npx_args).await?;
        insert_args(&mut transaction, &agent.id, "uvx", &agent.uvx_args).await?;
    }
    transaction.commit().await?;
    Ok(synced_at_ms)
}

async fn insert_args(
    transaction: &mut toasty::Transaction<'_>,
    agent_id: &str,
    kind: &str,
    args: &[String],
) -> anyhow::Result<()> {
    for (index, value) in args.iter().enumerate() {
        orm::AcpRegistryAgentArgRow::create()
            .agent_id(agent_id.to_owned())
            .distribution_kind(kind.to_owned())
            .position(index as i64)
            .value(value.clone())
            .exec(transaction)
            .await?;
    }
    Ok(())
}
