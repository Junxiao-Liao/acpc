use std::collections::BTreeMap;
use std::path::Path;

use acpc_core::{
    HandoffPolicy, Harness, LocalEventStore, RegistryAgentCandidate, RegistryResolution, TierMode,
    cached_registry_catalog, probe_harness, record_model_effort_options, sync_official_registry,
};
use acpc_protocol::capabilities::HarnessLoginConfig;
use anyhow::{anyhow, bail};
use rust_i18n::t;

use crate::arguments::{CliCommand, ConfigCommand, FusionCommand, HarnessCommand};
use crate::launch_session::canonical_cwd;
use crate::strings::cli;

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
                println!("{}", t!(cli::HARNESS_NONE_CONFIGURED));
                return Ok(());
            }
            for (id, harness) in harnesses {
                let marker = if settings.lead_harness.as_deref() == Some(id.as_str()) {
                    t!(cli::HARNESS_DEFAULT_MARKER).into_owned()
                } else {
                    String::new()
                };
                let args = format_args(&harness.args);
                let model = harness
                    .default_model()
                    .map(|m| t!(cli::HARNESS_MODEL_SUFFIX, model = m).into_owned())
                    .unwrap_or_default();
                println!("{id}{marker}\t{}{args}{model}", harness.command);
            }
            Ok(())
        }
        HarnessCommand::Sync => {
            let snapshot = sync_official_registry(store).await?;
            println!("{}", t!(cli::HARNESS_SYNCED, count = snapshot.agents.len()));
            print_catalog(&snapshot.agents);
            Ok(())
        }
        HarnessCommand::Catalog => {
            let snapshot = cached_registry_catalog(store).await?;
            if snapshot.agents.is_empty() {
                println!("{}", t!(cli::HARNESS_CACHE_EMPTY));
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
                bail!(t!(cli::HARNESS_AGENT_NOT_FOUND, id = id).to_string());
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
                            t!(
                                cli::HARNESS_RUNNER_CONSENT_REQUIRED,
                                id = id,
                                runner = runner,
                                command = command,
                                args = format_args(&args),
                                package = package
                            )
                            .to_string()
                        );
                    }
                    if !runner_available {
                        eprintln!(
                            "{}",
                            t!(cli::HARNESS_RUNNER_MISSING_WARNING, runner = runner)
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
                        .unwrap_or_else(|| t!(cli::HARNESS_REPOSITORY_FALLBACK).into_owned());
                    bail!(
                        t!(
                            cli::HARNESS_BINARY_REQUIRED,
                            id = id,
                            bin = bin,
                            link = link
                        )
                        .to_string()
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
                "{}",
                t!(
                    cli::HARNESS_INSTALLED,
                    id = id,
                    command = harness.command,
                    args = format_args(&harness.args)
                )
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
            if let Some(model_id) = probe.current_model.as_deref() {
                record_model_effort_options(store, &id, model_id, probe.effort_options.clone())
                    .await;
            } else if !probe.effort_options.is_empty() {
                let _ = store
                    .replace_harness_effort_options(&id, probe.effort_options.clone())
                    .await;
            }
            println!("{id}\t{}\t{}", t!(cli::HARNESS_TEST_OK), probe.summary());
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
                    .ok_or_else(|| anyhow!(t!(cli::HARNESS_ENV_FORMAT_ERROR).to_string()))?;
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
            println!("{}", t!(cli::HARNESS_SAVED, id = id));
            Ok(())
        }
        HarnessCommand::Remove { id } => {
            if store.delete_harness(&id).await? {
                println!("{}", t!(cli::HARNESS_REMOVED, id = id));
                Ok(())
            } else {
                bail!(t!(cli::HARNESS_NOT_FOUND, id = id).to_string());
            }
        }
    }
}

fn print_catalog(agents: &[RegistryAgentCandidate]) {
    for item in agents {
        match &item.resolution {
            RegistryResolution::LocalBinary { command, args } => {
                println!(
                    "{}\t{}\t{}\t{}{}",
                    item.id,
                    t!(cli::HARNESS_BADGE_PATH),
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
                    t!(cli::HARNESS_BADGE_RUNNER_CONSENT, runner = runner).into_owned()
                } else {
                    t!(cli::HARNESS_BADGE_RUNNER_MISSING, runner = runner).into_owned()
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
                println!(
                    "{}\t{}\t{}\t{target}",
                    item.id,
                    t!(cli::HARNESS_BADGE_INSTALL),
                    item.name
                );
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
            let default_model = t!(cli::FUSION_DEFAULT_MODEL_LABEL);
            println!(
                "{}",
                t!(cli::FUSION_MODE_LINE, mode = settings.tier_mode.label())
            );
            println!(
                "{}",
                t!(
                    cli::FUSION_LEAD_LINE,
                    harness = settings.lead_harness.as_deref().unwrap_or("-"),
                    model = settings
                        .lead_model
                        .as_deref()
                        .unwrap_or(default_model.as_ref())
                )
            );
            if settings.tier_mode == TierMode::ThreeTier {
                println!(
                    "{}",
                    t!(
                        cli::FUSION_MIDDLE_LINE,
                        harness = settings.middle_harness.as_deref().unwrap_or("-"),
                        model = settings
                            .middle_model
                            .as_deref()
                            .unwrap_or(default_model.as_ref())
                    )
                );
            }
            if settings.tier_mode != TierMode::Solo {
                println!(
                    "{}",
                    t!(
                        cli::FUSION_WORKER_LINE,
                        harness = settings.worker_harness.as_deref().unwrap_or("-"),
                        model = settings
                            .worker_model
                            .as_deref()
                            .unwrap_or(default_model.as_ref())
                    )
                );
                println!(
                    "{}",
                    t!(
                        cli::FUSION_DELEGATION_LINE,
                        policy = settings.delegation_policy.as_str()
                    )
                );
                println!(
                    "{}",
                    t!(
                        cli::FUSION_DELEGATION_TIMEOUT_LINE,
                        seconds = settings.delegation_timeout_secs
                    )
                );
                let workers_state = if settings.allow_automated_workers {
                    t!(cli::FUSION_WORKERS_AUTHORIZED)
                } else {
                    t!(cli::FUSION_WORKERS_NOT_AUTHORIZED)
                };
                println!(
                    "{}",
                    t!(cli::FUSION_WORKERS_LINE, state = workers_state.as_ref())
                );
                let brief_state = if settings.delegation_include_session_brief {
                    t!(cli::FUSION_SESSION_BRIEF_ENABLED)
                } else {
                    t!(cli::FUSION_SESSION_BRIEF_DISABLED)
                };
                println!(
                    "{}",
                    t!(cli::FUSION_SESSION_BRIEF_LINE, state = brief_state.as_ref())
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
            delegation_timeout_secs,
            include_session_brief,
        } => {
            let registry = store.load_registry().await?;
            let mut settings = store.load_settings().await?;
            if let Some(mode_str) = mode {
                settings.tier_mode = TierMode::parse(&mode_str).ok_or_else(|| {
                    anyhow!(t!(cli::FUSION_INVALID_MODE, mode = mode_str).to_string())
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
                        anyhow!(t!(cli::INVALID_DELEGATION_POLICY, value = value).to_string())
                    })?;
            }
            if let Some(value) = delegation_timeout_secs {
                if !(1..=acpc_protocol::orchestration::DELEGATION_MAX_TIMEOUT_SECS).contains(&value) {
                    bail!(t!(cli::INVALID_DELEGATION_TIMEOUT, value = value).to_string());
                }
                settings.delegation_timeout_secs = value;
            }
            if let Some(include) = include_session_brief {
                settings.delegation_include_session_brief = include;
            }
            store.save_settings(&settings).await?;
            println!(
                "{}",
                t!(cli::FUSION_SAVED, mode = settings.tier_mode.label())
            );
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
                    .ok_or_else(|| anyhow!(t!(cli::CONFIG_SUMMARIZE_WITH_REQUIRED).to_string()))?;
                let registry = store.load_registry().await?;
                registry.harness(&target)?;
                settings.handoff = Some(HandoffPolicy {
                    summarize_with: target,
                    minimum_events,
                });
            }
            store.save_settings(&settings).await?;
            println!("{}", t!(cli::CONFIG_HANDOFF_UPDATED));
            Ok(())
        }
        ConfigCommand::AddDir { path } => {
            if !settings.additional_directories.contains(&path) {
                settings.additional_directories.push(path);
            }
            store.save_settings(&settings).await?;
            println!("{}", t!(cli::CONFIG_DIR_ADDED));
            Ok(())
        }
        ConfigCommand::ClearDirs => {
            settings.additional_directories.clear();
            store.save_settings(&settings).await?;
            println!("{}", t!(cli::CONFIG_DIRS_CLEARED));
            Ok(())
        }
    }
}

async fn run_sessions(store: &LocalEventStore) -> anyhow::Result<()> {
    let sessions = store.recent_sessions().await?;
    if sessions.is_empty() {
        println!("{}", t!(cli::SESSIONS_NONE));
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
