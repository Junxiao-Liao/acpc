rust_i18n::i18n!("locales");

mod bridge;
mod cli;
mod export_file;
mod plain;
mod strings;
mod tui_app;
mod update;
mod worker_cli;

use acpc_core::tier_preferences::remembered_candidate;
use acpc_protocol::orchestration::Tier;

pub(crate) use bridge::plain_commands as terminal_bridge_commands;
pub(crate) use bridge::remote_bridge;
pub(crate) use bridge::remote_host;
pub(crate) use cli::arguments;
pub(crate) use cli::commands as cli_commands;
pub(crate) use cli::launch_session;
pub(crate) use plain::export as terminal_export;
pub(crate) use plain::form as terminal_form;
pub(crate) use plain::input as terminal_input;
pub(crate) use plain::native_session;
pub(crate) use plain::orchestration_output;
pub(crate) use plain::replay;
pub(crate) use plain::session as terminal_session;
pub(crate) use plain::session_output;
pub(crate) use plain::terminal;
pub(crate) use plain::text as terminal_text;
pub(crate) use update::cli_progress;
pub(crate) use update::path_entries as self_uninstall_path;
pub(crate) use update::release as self_update_release;
pub(crate) use update::self_uninstall;
pub(crate) use update::self_update;

use std::path::{Path, PathBuf};

use acpc_core::local_events::LocalEventStore;
use acpc_core::{ActiveOrchestration, NativeConnection, default_data_dir};
use anyhow::{anyhow, bail};
use arguments::Arguments;
use clap::Parser;
use launch_session::canonical_cwd;
use plain::launch::PlainLaunch;
use rust_i18n::t;
use uuid::Uuid;

use crate::strings::cli as cli_strings;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let raw_args = std::env::args().skip(1).collect::<Vec<_>>();
    if raw_args.first().is_some_and(|arg| arg == "_mcp") {
        return worker_cli::run_mcp().await;
    }
    if raw_args.first().is_some_and(|arg| arg == "_worker") {
        let action = raw_args.get(1).map_or("", String::as_str);
        let args = raw_args.get(2..).unwrap_or(&[]);
        return worker_cli::run_worker(action, args).await;
    }
    let args = Arguments::parse();
    let bridge_token = args
        .bridge_token
        .clone()
        .or_else(|| std::env::var("ACPC_BRIDGE_TOKEN").ok());
    if let Some(token) = bridge_token.as_deref() {
        acpc_core::diagnostics::register_secret(token);
    }
    if let Some(remote_origin) = &args.remote_host {
        return remote_host::run_remote_cloud(remote_origin, bridge_token).await;
    }
    if let Some(arguments::CliCommand::Update {
        version,
        check,
        force,
    }) = &args.command
    {
        return self_update::run(version.as_deref(), *check, *force).await;
    }
    if let Some(arguments::CliCommand::Uninstall { purge, yes }) = &args.command {
        let data_dir = resolve_data_dir(args.data_dir)?;
        return self_uninstall::run(&data_dir, *purge, *yes);
    }
    let data_dir = resolve_data_dir(args.data_dir.clone())?;
    acpc_core::diagnostics::initialize_from_environment(
        data_dir.clone(),
        args.log_file.clone(),
        args.trace_acp,
    );
    let store = LocalEventStore::open(&data_dir).await?;
    let maintenance = args.command.is_none() && args.replay.is_none() && !args.list_native;
    let retention = maintenance.then(|| store.spawn_retention_maintenance());
    let result = Box::pin(local_main(args, bridge_token, store.clone())).await;
    if let Some(retention) = retention {
        retention.abort();
        let _ = retention.await;
    }
    store.checkpoint_wal().await;
    result
}

async fn local_main(
    args: Arguments,
    bridge_token: Option<String>,
    store: LocalEventStore,
) -> anyhow::Result<()> {
    if let Some(command) = args.command {
        return Box::pin(cli_commands::run(&store, command, args.cwd.as_deref())).await;
    }
    if let Some(logical_session_id) = args.replay {
        return replay::run(&store, logical_session_id, args.after_seq.unwrap_or(0)).await;
    }

    let prompt = args.prompt.or(args.positional_prompt);
    let local_cwd = canonical_cwd(args.cwd.as_deref())?;
    let headless_posture = build_headless_posture(
        args.allow_write,
        &args.allow_exec,
        args.dangerously_allow_all,
        &local_cwd,
    )?;

    if args.list_native {
        return list_native_sessions(&store, args.harness.as_deref(), &local_cwd).await;
    }

    let (resume_id, open_resume_picker) = parse_resume_arg(
        &store,
        &local_cwd,
        args.continue_latest,
        args.resume.as_deref(),
    )
    .await?;

    let cli_orchestration = build_cli_orchestration(
        &store,
        DelegationArguments {
            worker: args.worker,
            worker_model: args.worker_model,
            middle: args.middle,
            middle_model: args.middle_model,
            allow_automated_workers: args.allow_automated_workers,
            delegation_policy: args.delegation_policy,
        },
    )
    .await?;

    if prompt.is_none() && tui_app::should_use_fullscreen(args.plain) {
        return Box::pin(tui_app::run_app(tui_app::AppLaunch {
            store,
            local_cwd,
            harness_override: args.harness,
            model_override: args.model,
            resume_id,
            open_resume_picker,
            orchestration_override: cli_orchestration,
            bridge_host: args.bridge_host,
            bridge_token,
        }))
        .await;
    }

    Box::pin(plain::launch::run(
        &store,
        PlainLaunch {
            cwd: args.cwd,
            harness: args.harness,
            model: args.model,
            resume_id,
            prompt,
            orchestration_override: cli_orchestration,
            bridge_host: args.bridge_host,
            bridge_token,
            headless_posture,
        },
    ))
    .await
}

async fn list_native_sessions(
    store: &LocalEventStore,
    harness_override: Option<&str>,
    local_cwd: &Path,
) -> anyhow::Result<()> {
    let registry = store.load_registry().await?;
    let settings = store.load_settings().await?;
    let harness_id = harness_override
        .or_else(|| settings.effective_lead(&registry))
        .ok_or_else(|| anyhow!(t!(cli_strings::NO_HARNESS_CONFIGURED).to_string()))?;
    let harness = registry.harness(harness_id)?;
    let wire_cwd = harness.wire_cwd(local_cwd)?.to_owned();
    let mut connection = NativeConnection::launch(harness, local_cwd, false).await?;
    let listed = connection.list_sessions(&wire_cwd).await;
    connection.shutdown().await;
    native_session::write_native_list(&listed?)
}

fn build_headless_posture(
    allow_write: bool,
    allow_exec: &[String],
    dangerously_allow_all: bool,
    local_cwd: &Path,
) -> anyhow::Result<acpc_core::approvals::HeadlessPosture> {
    let mut exec_rules = Vec::new();
    for spec in allow_exec {
        let rule =
            acpc_core::approvals::HeadlessPosture::parse_exec_rule(spec).ok_or_else(|| {
                anyhow!(t!(cli_strings::INVALID_ALLOW_EXEC_RULE, spec = spec).to_string())
            })?;
        exec_rules.push(rule);
    }
    Ok(acpc_core::approvals::HeadlessPosture {
        allow_write,
        exec_rules,
        allow_all: dangerously_allow_all,
        workspace_root: Some(local_cwd.to_path_buf()),
    })
}

struct DelegationArguments {
    worker: Option<String>,
    worker_model: Option<String>,
    middle: Option<String>,
    middle_model: Option<String>,
    allow_automated_workers: bool,
    delegation_policy: Option<String>,
}

async fn build_cli_orchestration(
    store: &LocalEventStore,
    arguments: DelegationArguments,
) -> anyhow::Result<Option<ActiveOrchestration>> {
    let Some(worker) = arguments.worker else {
        return Ok(None);
    };
    if !arguments.allow_automated_workers {
        bail!(t!(cli_strings::AUTOMATED_WORKERS_REQUIRE_FLAG).to_string());
    }
    let delegation_policy = match arguments.delegation_policy.as_deref() {
        Some(value) => acpc_core::DelegationPolicy::parse(value).ok_or_else(|| {
            anyhow!(t!(cli_strings::INVALID_DELEGATION_POLICY, value = value).to_string())
        })?,
        None => acpc_core::DelegationPolicy::Flexible,
    };
    let middle = match arguments.middle {
        Some(middle) => {
            vec![remembered_candidate(store, Tier::Middle, &middle, arguments.middle_model).await]
        }
        None => Vec::new(),
    };
    Ok(Some(ActiveOrchestration {
        middle,
        worker: vec![
            remembered_candidate(store, Tier::Worker, &worker, arguments.worker_model).await,
        ],
        delegation_policy,
    }))
}

async fn parse_resume_arg(
    store: &LocalEventStore,
    local_cwd: &Path,
    continue_latest: bool,
    resume: Option<&str>,
) -> anyhow::Result<(Option<Uuid>, bool)> {
    if continue_latest {
        let cwd_str = local_cwd
            .to_str()
            .ok_or_else(|| anyhow!(t!(cli_strings::WORKSPACE_NOT_UTF8).to_string()))?;
        let latest = store
            .latest_session_for_cwd(cwd_str)
            .await?
            .ok_or_else(|| anyhow!(t!(cli_strings::NO_SAVED_SESSION).to_string()))?;
        return Ok((Some(latest), false));
    }
    match resume {
        None => Ok((None, false)),
        Some("pick") => Ok((None, true)),
        Some(value) => Ok((Some(Uuid::parse_str(value)?), false)),
    }
}

fn resolve_data_dir(data_dir: Option<PathBuf>) -> anyhow::Result<PathBuf> {
    match data_dir {
        Some(data_dir) => Ok(data_dir),
        None => default_data_dir(),
    }
}
