use std::collections::BTreeMap;
use std::path::Path;

use anyhow::{bail, ensure};

use crate::registry::{Harness, Registry};
use crate::registry_binary::{platform_key, resolve_binary};
use crate::registry_catalog::{Catalog, CatalogAgent};
use crate::registry_document::{Distribution, HarnessEntry, RegistryDocument};
use crate::registry_package::{resolve_npx, resolve_uvx};

pub(super) async fn resolve_document(
    path: &Path,
    document: RegistryDocument,
    catalog: Option<Catalog>,
) -> anyhow::Result<Registry> {
    let config_root = path.parent().unwrap_or(Path::new(""));
    let mut harnesses = BTreeMap::new();
    for (name, entry) in document.harnesses {
        let harness = match entry {
            HarnessEntry::Stdio {
                command,
                args,
                env,
                login,
                consumer_subscription,
            } => Harness::Stdio {
                command,
                args,
                env,
                binary_sha256: None,
                login,
                consumer_subscription,
            },
            HarnessEntry::Remote {
                endpoint,
                cwd,
                bearer_token,
                consumer_subscription,
            } => Harness::Remote {
                endpoint,
                cwd,
                bearer_token,
                consumer_subscription,
            },
            HarnessEntry::Registry {
                agent_id,
                version,
                distribution,
                binary_root,
                sha256,
                args,
                env,
                login,
                consumer_subscription,
            } => {
                let catalog = catalog
                    .as_ref()
                    .ok_or_else(|| anyhow::anyhow!("registry catalog is required"))?;
                let agent = select_agent(catalog, &agent_id, &version)?;
                let mut resolved = match distribution {
                    Distribution::Npx => {
                        let package = agent.distribution.npx.as_ref().ok_or_else(|| {
                            anyhow::anyhow!("registry distribution is unavailable")
                        })?;
                        resolve_npx(package, &version, &args, &env)?
                    }
                    Distribution::Uvx => {
                        let package = agent.distribution.uvx.as_ref().ok_or_else(|| {
                            anyhow::anyhow!("registry distribution is unavailable")
                        })?;
                        resolve_uvx(package, &version, &args, &env)?
                    }
                    Distribution::Binary => {
                        let binaries = agent.distribution.binary.as_ref().ok_or_else(|| {
                            anyhow::anyhow!("registry distribution is unavailable")
                        })?;
                        let binary = binaries.get(&platform_key()).ok_or_else(|| {
                            anyhow::anyhow!("registry binary platform is unavailable")
                        })?;
                        resolve_binary(
                            binary,
                            binary_root.as_deref(),
                            sha256.as_deref(),
                            config_root,
                            &args,
                            &env,
                        )
                        .await?
                    }
                };
                if let Harness::Stdio {
                    login: target_login,
                    consumer_subscription: target_consumer,
                    ..
                } = &mut resolved
                {
                    *target_login = login;
                    *target_consumer = consumer_subscription;
                }
                resolved
            }
        };
        harnesses.insert(name, harness);
    }
    Ok(Registry {
        harnesses,
        handoff: document.handoff,
        additional_directories: document.additional_directories,
    })
}

fn select_agent<'a>(
    catalog: &'a Catalog,
    id: &str,
    version: &str,
) -> anyhow::Result<&'a CatalogAgent> {
    let mut matches = catalog
        .agents
        .iter()
        .filter(|agent| agent.id == id && agent.version == version);
    let Some(agent) = matches.next() else {
        bail!("registry agent version is unavailable");
    };
    ensure!(
        matches.next().is_none(),
        "registry agent version is duplicated"
    );
    Ok(agent)
}
