use super::tiers_cmd::non_empty;
use std::collections::BTreeMap;
use std::path::Path;

use acpc_core::{
    Harness, LocalEventStore, RegistryAgentCandidate, RegistryResolution, cached_registry_catalog,
    probe_harness, record_model_effort_options, sync_official_registry,
};
use acpc_protocol::capabilities::HarnessLoginConfig;
use anyhow::{anyhow, bail};
use rust_i18n::t;

use crate::arguments::{AddHarnessArguments, HarnessCommand, InstallHarnessArguments};
use crate::cli::terminal_output::{write_stderr_line, write_stdout_line, write_stdout_table};
use crate::launch_session::canonical_cwd;
use crate::strings::{app, cli, connect};

pub(super) async fn run_harness(
    store: &LocalEventStore,
    action: HarnessCommand,
    cwd: Option<&Path>,
) -> anyhow::Result<()> {
    match action {
        HarnessCommand::List => list_harnesses(store).await,
        HarnessCommand::Sync => sync_catalog(store).await,
        HarnessCommand::Catalog => show_cached_catalog(store).await,
        HarnessCommand::Install(arguments) => install_harness(store, arguments).await,
        HarnessCommand::Test { id } => test_harness(store, &id, cwd).await,
        HarnessCommand::Add(arguments) => add_harness(store, arguments).await,
        HarnessCommand::Remove { id } => remove_harness(store, &id).await,
    }
}

async fn list_harnesses(store: &LocalEventStore) -> anyhow::Result<()> {
    let harnesses = store.list_harnesses().await?;
    let settings = store.load_settings().await?;
    if harnesses.is_empty() {
        write_stdout_line(t!(cli::NO_HARNESSES_CONFIGURED))?;
        return Ok(());
    }
    let rows = harnesses
        .into_iter()
        .map(|(id, harness)| {
            let is_lead = settings.lead_harness.as_deref() == Some(id.as_str());
            [
                id,
                format!("{}{}", harness.command, format_args(&harness.args)),
                harness.default_model().unwrap_or_default().to_owned(),
                if is_lead {
                    t!(cli::HARNESS_LEAD_MARKER).into_owned()
                } else {
                    String::new()
                },
            ]
        })
        .collect::<Vec<_>>();
    write_stdout_table(&rows)?;
    Ok(())
}

async fn sync_catalog(store: &LocalEventStore) -> anyhow::Result<()> {
    let snapshot = sync_official_registry(store).await?;
    write_catalog(&snapshot.agents)?;
    write_stderr_line(t!(app::SYNCED_AGENTS, count = snapshot.agents.len()));
    Ok(())
}

async fn show_cached_catalog(store: &LocalEventStore) -> anyhow::Result<()> {
    let snapshot = cached_registry_catalog(store).await?;
    if snapshot.agents.is_empty() {
        write_stdout_line(t!(cli::HARNESS_CACHE_EMPTY))?;
        return Ok(());
    }
    write_catalog(&snapshot.agents)?;
    Ok(())
}

async fn install_harness(
    store: &LocalEventStore,
    arguments: InstallHarnessArguments,
) -> anyhow::Result<()> {
    let id = arguments.id;
    let snapshot = cached_registry_catalog(store).await?;
    let Some(candidate) = snapshot.agents.into_iter().find(|entry| entry.id == id) else {
        bail!(t!(cli::HARNESS_AGENT_NOT_FOUND, id = id).to_string());
    };
    let (command, args) = installable_command(candidate, arguments.consent_runner)?;
    let harness = Harness {
        command,
        args,
        env: BTreeMap::new(),
        login: None,
        consumer_subscription: arguments.consumer_subscription,
        default_model: arguments.model.as_deref().and_then(non_empty),
    };
    save_harness(store, &id, &harness, arguments.default).await?;
    write_stdout_line(t!(
        cli::HARNESS_INSTALLED,
        id = id,
        command = harness.command,
        args = format_args(&harness.args)
    ))?;
    Ok(())
}

fn installable_command(
    candidate: RegistryAgentCandidate,
    consent_runner: bool,
) -> anyhow::Result<(String, Vec<String>)> {
    match candidate.resolution.clone() {
        RegistryResolution::LocalBinary { command, args } => Ok((command, args)),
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
                        id = candidate.id,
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
            Ok((command, args))
        }
        RegistryResolution::Unavailable {
            expected_binary, ..
        } => {
            let bin = expected_binary.as_deref().unwrap_or(&candidate.id);
            let message = match agent_page(&candidate) {
                Some(link) => t!(
                    cli::HARNESS_BINARY_REQUIRED_FROM,
                    id = candidate.id,
                    bin = bin,
                    link = link
                ),
                None => t!(cli::HARNESS_BINARY_REQUIRED, id = candidate.id, bin = bin),
            };
            bail!(message.to_string());
        }
    }
}

async fn test_harness(store: &LocalEventStore, id: &str, cwd: Option<&Path>) -> anyhow::Result<()> {
    let registry = store.load_registry().await?;
    let harness = registry.harness(id)?;
    let local_cwd = canonical_cwd(cwd)?;
    let probe = probe_harness(harness, &local_cwd).await?;
    if !probe.models.is_empty() {
        let _ = store.replace_harness_models(id, probe.models.clone()).await;
    }
    if let Some(model_id) = probe.current_model.as_deref() {
        record_model_effort_options(store, id, model_id, probe.effort_options.clone()).await;
    } else if !probe.effort_options.is_empty() {
        let _ = store
            .replace_harness_effort_options(id, probe.effort_options.clone())
            .await;
    }
    write_stdout_line(format_args!(
        "{id}\t{}\t{}",
        t!(cli::HARNESS_TEST_OK),
        probe.summary()
    ))?;
    Ok(())
}

async fn add_harness(
    store: &LocalEventStore,
    arguments: AddHarnessArguments,
) -> anyhow::Result<()> {
    let env = parse_environment(&arguments.env)?;
    let login_args = arguments.login_args;
    let login = arguments.login_command.map(|command| HarnessLoginConfig {
        command,
        args: login_args,
    });
    let harness = Harness {
        command: arguments.command,
        args: arguments.args,
        env,
        login,
        consumer_subscription: arguments.consumer_subscription,
        default_model: arguments.model.as_deref().and_then(non_empty),
    };
    save_harness(store, &arguments.id, &harness, arguments.default).await?;
    write_stdout_line(t!(cli::HARNESS_SAVED, id = arguments.id))?;
    Ok(())
}

fn parse_environment(pairs: &[String]) -> anyhow::Result<BTreeMap<String, String>> {
    pairs
        .iter()
        .map(|pair| {
            pair.split_once('=')
                .map(|(key, value)| (key.to_owned(), value.to_owned()))
                .ok_or_else(|| anyhow!(t!(cli::HARNESS_ENV_FORMAT_ERROR, entry = pair).to_string()))
        })
        .collect()
}

async fn save_harness(
    store: &LocalEventStore,
    id: &str,
    harness: &Harness,
    make_default: bool,
) -> anyhow::Result<()> {
    store.upsert_harness(id, harness).await?;
    if make_default {
        let lead_harness = Some(id.to_owned());
        store
            .update_settings(|settings| {
                settings.lead_harness = lead_harness;
                Ok(())
            })
            .await?;
    }
    Ok(())
}

async fn remove_harness(store: &LocalEventStore, id: &str) -> anyhow::Result<()> {
    if !store.delete_harness(id).await? {
        bail!(t!(cli::HARNESS_NOT_FOUND, id = id).to_string());
    }
    write_stdout_line(t!(cli::HARNESS_REMOVED, id = id))?;
    Ok(())
}

fn write_catalog(agents: &[RegistryAgentCandidate]) -> std::io::Result<()> {
    let rows = agents
        .iter()
        .map(|agent| {
            let (state, source) = match &agent.resolution {
                RegistryResolution::LocalBinary { command, args } => (
                    t!(connect::AGENT_INSTALLED),
                    format!("{command}{}", format_args(args)),
                ),
                RegistryResolution::PackageRunner {
                    runner,
                    command,
                    args,
                    runner_available,
                    ..
                } => (
                    if *runner_available {
                        t!(connect::AGENT_RUNS_WITH, runner = runner)
                    } else {
                        t!(connect::AGENT_NEEDS_RUNNER, runner = runner)
                    },
                    format!("{command}{}", format_args(args)),
                ),
                RegistryResolution::Unavailable { .. } => (
                    t!(connect::AGENT_NOT_INSTALLED),
                    agent_page(agent).unwrap_or_default().to_owned(),
                ),
            };
            [
                agent.id.clone(),
                state.into_owned(),
                agent.name.clone(),
                source,
            ]
        })
        .collect::<Vec<_>>();
    write_stdout_table(&rows)
}

fn agent_page(agent: &RegistryAgentCandidate) -> Option<&str> {
    agent.website.as_deref().or(agent.repository.as_deref())
}

fn format_args(args: &[String]) -> String {
    if args.is_empty() {
        String::new()
    } else {
        format!(" {}", args.join(" "))
    }
}
