use super::fusion_cmd::non_empty;
use std::collections::BTreeMap;
use std::path::Path;

use acpc_core::{
    Harness, LocalEventStore, RegistryAgentCandidate, RegistryResolution, cached_registry_catalog,
    probe_harness, record_model_effort_options, sync_official_registry,
};
use acpc_protocol::capabilities::HarnessLoginConfig;
use anyhow::{anyhow, bail};
use rust_i18n::t;

use crate::arguments::HarnessCommand;
use crate::cli::terminal_output::{write_stderr_line, write_stdout_line};
use crate::launch_session::canonical_cwd;
use crate::strings::cli;

pub(super) async fn run_harness(
    store: &LocalEventStore,
    action: HarnessCommand,
    cwd: Option<&Path>,
) -> anyhow::Result<()> {
    match action {
        HarnessCommand::List => {
            let harnesses = store.list_harnesses().await?;
            let settings = store.load_settings().await?;
            if harnesses.is_empty() {
                write_stdout_line(t!(cli::HARNESS_NONE_CONFIGURED))?;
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
                    .map_or_default(|m| t!(cli::HARNESS_MODEL_SUFFIX, model = m).into_owned());
                write_stdout_line(format_args!(
                    "{id}{marker}\t{}{args}{model}",
                    harness.command
                ))?;
            }
            Ok(())
        }
        HarnessCommand::Sync => {
            let snapshot = sync_official_registry(store).await?;
            write_stdout_line(t!(cli::HARNESS_SYNCED, count = snapshot.agents.len()))?;
            print_catalog(&snapshot.agents)?;
            Ok(())
        }
        HarnessCommand::Catalog => {
            let snapshot = cached_registry_catalog(store).await?;
            if snapshot.agents.is_empty() {
                write_stdout_line(t!(cli::HARNESS_CACHE_EMPTY))?;
                return Ok(());
            }
            print_catalog(&snapshot.agents)?;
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
                        write_stderr_line(t!(cli::HARNESS_RUNNER_MISSING_WARNING, runner = runner));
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
            write_stdout_line(t!(
                cli::HARNESS_INSTALLED,
                id = id,
                command = harness.command,
                args = format_args(&harness.args)
            ))?;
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
            write_stdout_line(format_args!(
                "{id}\t{}\t{}",
                t!(cli::HARNESS_TEST_OK),
                probe.summary()
            ))?;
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
            write_stdout_line(t!(cli::HARNESS_SAVED, id = id))?;
            Ok(())
        }
        HarnessCommand::Remove { id } => {
            if store.delete_harness(&id).await? {
                write_stdout_line(t!(cli::HARNESS_REMOVED, id = id))?;
                Ok(())
            } else {
                bail!(t!(cli::HARNESS_NOT_FOUND, id = id).to_string());
            }
        }
    }
}

fn print_catalog(agents: &[RegistryAgentCandidate]) -> std::io::Result<()> {
    for item in agents {
        match &item.resolution {
            RegistryResolution::LocalBinary { command, args } => {
                write_stdout_line(format_args!(
                    "{}\t{}\t{}\t{}{}",
                    item.id,
                    t!(cli::HARNESS_BADGE_PATH),
                    item.name,
                    command,
                    format_args(args)
                ))?;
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
                write_stdout_line(format_args!(
                    "{}\t{badge}\t{}\t{}{}",
                    item.id,
                    item.name,
                    command,
                    format_args(args)
                ))?;
            }
            RegistryResolution::Unavailable {
                expected_binary, ..
            } => {
                let target = expected_binary
                    .as_deref()
                    .or(item.website.as_deref())
                    .or(item.repository.as_deref())
                    .unwrap_or("-");
                write_stdout_line(format_args!(
                    "{}\t{}\t{}\t{target}",
                    item.id,
                    t!(cli::HARNESS_BADGE_INSTALL),
                    item.name
                ))?;
            }
        }
    }
    Ok(())
}

fn format_args(args: &[String]) -> String {
    if args.is_empty() {
        String::new()
    } else {
        format!(" {}", args.join(" "))
    }
}
