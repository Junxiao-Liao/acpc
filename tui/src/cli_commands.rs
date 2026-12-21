use std::collections::BTreeMap;
use std::path::Path;

use acpc_core::{
    HandoffPolicy, Harness, LocalEventStore, RegistryAgentCandidate, RegistryResolution, TierMode,
    cached_registry_catalog, probe_harness, sync_official_registry,
};
use acpc_protocol::capabilities::HarnessLoginConfig;
use anyhow::{anyhow, bail};

use crate::arguments::{CliCommand, ConfigCommand, FusionCommand, HarnessCommand};
use crate::launch_session::canonical_cwd;

pub async fn run(
    store: &LocalEventStore,
    command: CliCommand,
    cwd: Option<&Path>,
) -> anyhow::Result<()> {
    match command {
        CliCommand::Harness { action } => run_harness(store, action, cwd).await,
        CliCommand::Fusion { action } => run_fusion(store, action).await,
        CliCommand::Config { action } => run_config(store, action).await,
        CliCommand::Sessions => run_sessions(store).await,
        CliCommand::Update { .. } | CliCommand::Uninstall { .. } => Ok(()),
    }
}

async fn run_harness(
    store: &LocalEventStore,
    action: HarnessCommand,
    cwd: Option<&Path>,
) -> anyhow::Result<()> {
    match action {
        HarnessCommand::List => {
            let harnesses = store.list_harnesses().await?;
            let settings = store.load_settings().await?;
            if harnesses.is_empty() {
                println!(
                    "No harnesses configured. Run `acpc` to set up interactively, `acpc harness sync`, or `acpc harness add <id> <command>`."
                );
                return Ok(());
            }
            for (id, harness) in harnesses {
                let marker = if settings.lead_harness.as_deref() == Some(id.as_str()) {
                    " (default)"
                } else {
                    ""
                };
                let args = format_args(&harness.args);
                let model = harness
                    .default_model()
                    .map(|m| format!("\tmodel={m}"))
                    .unwrap_or_default();
                println!("{id}{marker}\t{}{args}{model}", harness.command);
            }
            Ok(())
        }
        HarnessCommand::Sync => {
            let snapshot = sync_official_registry(store).await?;
            println!(
                "Synced {} agent(s) from the official ACP Registry.",
                snapshot.agents.len()
            );
            print_catalog(&snapshot.agents);
            Ok(())
        }
        HarnessCommand::Catalog => {
            let snapshot = cached_registry_catalog(store).await?;
            if snapshot.agents.is_empty() {
                println!(
                    "ACP Registry cache is empty. Run `acpc harness sync` to fetch the official registry."
                );
                return Ok(());
            }
            print_catalog(&snapshot.agents);
            Ok(())
        }
        HarnessCommand::Install {
            id,
            consent_runner,
            consumer_subscription,
            model,
            default,
        } => {
            let snapshot = cached_registry_catalog(store).await?;
            let Some(candidate) = snapshot.agents.into_iter().find(|entry| entry.id == id) else {
                bail!(
                    "agent '{id}' not found in cached ACP Registry; run `acpc harness sync` first or use `acpc harness add`"
                );
            };
            let (command, args) = match candidate.resolution {
                RegistryResolution::LocalBinary { command, args } => (command, args),
                RegistryResolution::PackageRunner {
                    runner,
                    package,
                    command,
                    args,
                    runner_available,
                } => {
                    if !consent_runner {
                        bail!(
                            "'{id}' is not on local PATH and requires {runner} ({command}{}). Re-run with --consent-runner to explicitly allow package-runner execution for '{package}'.",
                            format_args(&args)
                        );
                    }
                    if !runner_available {
                        eprintln!(
                            "Warning: '{runner}' was not detected on PATH; saving command anyway."
                        );
                    }
                    (command, args)
                }
                RegistryResolution::Unavailable {
                    expected_binary, ..
                } => {
                    let bin = expected_binary.as_deref().unwrap_or(&id);
                    let link = candidate
                        .website
                        .or(candidate.repository)
                        .unwrap_or_else(|| "the agent's repository".to_owned());
                    bail!(
                        "'{id}' requires local binary '{bin}' which was not found on PATH; install it from {link} or configure it with `acpc harness add`"
                    );
                }
            };
            let harness = Harness {
                command,
                args,
                env: BTreeMap::new(),
                login: None,
                consumer_subscription,
                default_model: model.and_then(non_empty),
            };
            store.upsert_harness(&id, &harness).await?;
            if default {
                let mut settings = store.load_settings().await?;
                settings.lead_harness = Some(id.clone());
                store.save_settings(&settings).await?;
            }
            println!(
                "Installed harness '{id}' ({}{}).",
                harness.command,
                format_args(&harness.args)
            );
            Ok(())
        }
        HarnessCommand::Test { id } => {
            let registry = store.load_registry().await?;
            let harness = registry.harness(&id)?;
            let local_cwd = canonical_cwd(cwd)?;
            let probe = probe_harness(harness, &local_cwd).await?;
            if !probe.models.is_empty() {
                let _ = store
                    .replace_harness_models(&id, probe.models.clone())
                    .await;
            }
            println!("{id}\tOK\t{}", probe.summary());
            Ok(())
        }
        HarnessCommand::Add {
            id,
            command,
            args,
            env,
            login_command,
            login_args,
            consumer_subscription,
            model,
            default,
        } => {
            let mut env_map = BTreeMap::new();
            for pair in env {
                let (key, value) = pair
                    .split_once('=')
                    .ok_or_else(|| anyhow!("--env must be in KEY=VALUE format"))?;
                env_map.insert(key.to_owned(), value.to_owned());
            }
            let login = login_command.map(|cmd| HarnessLoginConfig {
                command: cmd,
                args: login_args,
            });
            let harness = Harness {
                command,
                args,
                env: env_map,
                login,
                consumer_subscription,
                default_model: model.and_then(non_empty),
            };
            store.upsert_harness(&id, &harness).await?;
            if default {
                let mut settings = store.load_settings().await?;
                settings.lead_harness = Some(id.clone());
                store.save_settings(&settings).await?;
            }
            println!("Saved harness '{id}'.");
            Ok(())
        }
        HarnessCommand::Remove { id } => {
            if store.delete_harness(&id).await? {
                println!("Removed harness '{id}'.");
                Ok(())
            } else {
                bail!("harness '{id}' not found");
            }
        }
    }
}

fn print_catalog(agents: &[RegistryAgentCandidate]) {
    for item in agents {
        match &item.resolution {
            RegistryResolution::LocalBinary { command, args } => {
                println!(
                    "{}\t[PATH]\t{}\t{}{}",
                    item.id,
                    item.name,
                    command,
                    format_args(args)
                );
            }
            RegistryResolution::PackageRunner {
                runner,
                command,
                args,
                runner_available,
                ..
            } => {
                let badge = if *runner_available {
                    format!("[{runner}:consent]")
                } else {
                    format!("[{runner}:missing]")
                };
                println!(
                    "{}\t{badge}\t{}\t{}{}",
                    item.id,
                    item.name,
                    command,
                    format_args(args)
                );
            }
            RegistryResolution::Unavailable {
                expected_binary, ..
            } => {
                let target = expected_binary
                    .as_deref()
                    .or(item.website.as_deref())
                    .or(item.repository.as_deref())
                    .unwrap_or("-");
                println!("{}\t[install]\t{}\t{target}", item.id, item.name);
            }
        }
    }
}

fn format_args(args: &[String]) -> String {
    if args.is_empty() {
        String::new()
    } else {
        format!(" {}", args.join(" "))
    }
}

async fn run_fusion(store: &LocalEventStore, action: FusionCommand) -> anyhow::Result<()> {
    match action {
        FusionCommand::Show => {
            let settings = store.load_settings().await?;
            println!("mode:    {}", settings.tier_mode.label());
            println!(
                "lead:    {} ({})",
                settings.lead_harness.as_deref().unwrap_or("-"),
                settings.lead_model.as_deref().unwrap_or("default")
            );
            if settings.tier_mode == TierMode::ThreeTier {
                println!(
                    "middle:  {} ({})",
                    settings.middle_harness.as_deref().unwrap_or("-"),
                    settings.middle_model.as_deref().unwrap_or("default")
                );
            }
            if settings.tier_mode != TierMode::Solo {
                println!(
                    "worker:  {} ({})",
                    settings.worker_harness.as_deref().unwrap_or("-"),
                    settings.worker_model.as_deref().unwrap_or("default")
                );
                println!("delegation: {}", settings.delegation_policy.as_str());
                println!(
                    "workers: {}",
                    if settings.allow_automated_workers {
                        "authorized"
                    } else {
                        "not authorized"
                    }
                );
            }
            Ok(())
        }
        FusionCommand::Set {
            mode,
            lead,
            lead_model,
            middle,
            middle_model,
            worker,
            worker_model,
            allow_automated_workers,
            delegation_policy,
        } => {
            let registry = store.load_registry().await?;
            let mut settings = store.load_settings().await?;
            if let Some(mode_str) = mode {
                settings.tier_mode = TierMode::parse(&mode_str).ok_or_else(|| {
                    anyhow!("invalid mode '{mode_str}'; use solo, 2-tier, or 3-tier")
                })?;
            }
            if let Some(id) = lead {
                registry.harness(&id)?;
                settings.lead_harness = Some(id);
            }
            if let Some(model) = lead_model {
                settings.lead_model = non_empty(model);
            }
            if let Some(id) = middle {
                registry.harness(&id)?;
                settings.middle_harness = Some(id);
            }
            if let Some(model) = middle_model {
                settings.middle_model = non_empty(model);
            }
            if let Some(id) = worker {
                registry.harness(&id)?;
                settings.worker_harness = Some(id);
            }
            if let Some(model) = worker_model {
                settings.worker_model = non_empty(model);
            }
            if let Some(allow) = allow_automated_workers {
                settings.allow_automated_workers = allow;
            }
            if let Some(value) = delegation_policy {
                settings.delegation_policy = acpc_core::DelegationPolicy::parse(&value)
                    .ok_or_else(|| {
                        anyhow!("invalid delegation policy '{value}'; use flexible or coordinator")
                    })?;
            }
            store.save_settings(&settings).await?;
            println!("Saved Fusion settings ({}).", settings.tier_mode.label());
            Ok(())
        }
    }
}

async fn run_config(store: &LocalEventStore, action: ConfigCommand) -> anyhow::Result<()> {
    let mut settings = store.load_settings().await?;
    match action {
        ConfigCommand::Handoff {
            summarize_with,
            minimum_events,
            clear,
        } => {
            if clear {
                settings.handoff = None;
            } else {
                let target = summarize_with
                    .ok_or_else(|| anyhow!("--summarize-with is required unless --clear is set"))?;
                let registry = store.load_registry().await?;
                registry.harness(&target)?;
                settings.handoff = Some(HandoffPolicy {
                    summarize_with: target,
                    minimum_events,
                });
            }
            store.save_settings(&settings).await?;
            println!("Updated handoff configuration.");
            Ok(())
        }
        ConfigCommand::AddDir { path } => {
            if !settings.additional_directories.contains(&path) {
                settings.additional_directories.push(path);
            }
            store.save_settings(&settings).await?;
            println!("Added workspace directory.");
            Ok(())
        }
        ConfigCommand::ClearDirs => {
            settings.additional_directories.clear();
            store.save_settings(&settings).await?;
            println!("Cleared additional directories.");
            Ok(())
        }
    }
}

async fn run_sessions(store: &LocalEventStore) -> anyhow::Result<()> {
    let sessions = store.recent_sessions().await?;
    if sessions.is_empty() {
        println!("No local sessions yet.");
        return Ok(());
    }
    for item in sessions {
        println!("{}\t{}", item.id, item.cwd);
    }
    Ok(())
}

fn non_empty(value: String) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed == "default" || trimmed == "none" {
        None
    } else {
        Some(trimmed.to_owned())
    }
}
