rust_i18n::i18n!("locales");

mod approval_lines;
mod bridge;
mod cli;
mod clock_time;
mod export_file;
mod notice_text;
mod plain;
mod research_text;
mod strings;
mod termination;
mod time_ago;
mod tui_app;
mod update;
mod worker_status;

pub(crate) use bridge::plain_commands as terminal_bridge_commands;
pub(crate) use bridge::remote_bridge;
pub(crate) use bridge::remote_host;
pub(crate) use cli::arguments;
pub(crate) use cli::commands as cli_commands;
pub(crate) use cli::launch_session;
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
use std::process::ExitCode;
use std::time::Duration;

use acpc_core::local_events::LocalEventStore;
use acpc_core::orchestration::remove_leftover_directories_in_background;
use acpc_core::{NativeConnection, default_data_dir};
use anyhow::{anyhow, ensure};
use arguments::Arguments;
use clap::Parser;
use cli::piped_input::with_piped_input;
use cli::resume_arguments::CHOOSE_FROM_LIST;
use cli::saved_sessions::{choose_session, find_session};
use cli::session_tiers::session_orchestration;
use cli::terminal_output::{stdout_is_closed, write_stderr_line};
use launch_session::canonical_cwd;
use plain::launch::PlainLaunch;
use rust_i18n::t;
use uuid::Uuid;

use crate::strings::cli as cli_strings;
use crate::termination::termination_requested;
use crate::tui_app::cpu_profile::cpu_profile_line;

#[cfg(target_env = "musl")]
#[global_allocator]
static MEMORY: mimalloc::MiMalloc = mimalloc::MiMalloc;

const PROGRAM: &str = "acpc";

#[tokio::main]
async fn main() -> ExitCode {
    match run().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) if stdout_is_closed() => ExitCode::SUCCESS,
        Err(error) => {
            write_stderr_line(t!(cli_strings::ERROR_LINE, error = format!("{error:#}")));
            ExitCode::FAILURE
        }
    }
}

async fn run() -> anyhow::Result<()> {
    acpc_core::diagnostics::program_starts();
    let raw_args = std::env::args().skip(1).collect::<Vec<_>>();
    if let Some(outcome) = acpc_core::worker_process::run_if_requested(PROGRAM, &raw_args).await {
        return outcome;
    }
    let args = Arguments::parse().with_resume_command_as_option();
    let bridge_token = args.hosted.bridge_token.clone().or_else(|| {
        ["ACPC_REMOTE_CONTROL_TOKEN", "ACPC_BRIDGE_TOKEN"]
            .into_iter()
            .find_map(|name| std::env::var(name).ok())
    });
    if let Some(token) = bridge_token.as_deref() {
        acpc_core::diagnostics::register_secret(token);
    }
    if let Some(remote_origin) = &args.hosted.remote_host {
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
        let data_dir = resolve_data_dir(args.data.data_dir)?;
        return self_uninstall::run(&data_dir, *purge, *yes);
    }
    let data_dir = resolve_data_dir(args.data.data_dir.clone())?;
    acpc_core::diagnostics::initialize_from_environment(
        PROGRAM,
        Some(data_dir.clone()),
        args.data.log_file.clone(),
        args.data.trace_acp,
    );
    let result = Box::pin(run_with_store(args, bridge_token, &data_dir)).await;
    if let Some(saved) = acpc_core::diagnostics::finish_cpu_profile().await {
        write_stderr_line(cpu_profile_line(&saved));
    }
    acpc_core::diagnostics::finish_log().await;
    result
}

async fn run_with_store(
    args: Arguments,
    bridge_token: Option<String>,
    data_dir: &Path,
) -> anyhow::Result<()> {
    let store = LocalEventStore::open(data_dir).await?;
    let maintenance =
        args.command.is_none() && args.data.replay.is_none() && !args.data.list_native;
    let retention = maintenance.then(|| {
        remove_leftover_directories_in_background();
        store.spawn_retention_maintenance()
    });
    let result = Box::pin(local_main(args, bridge_token, store.clone())).await;
    if let Some(retention) = retention {
        retention.abort();
        let _ = retention.await;
    }
    save_history(&store).await;
    result
}

const SILENT_SAVING: Duration = Duration::from_secs(1);

async fn save_history(store: &LocalEventStore) {
    let mut saving = std::pin::pin!(store.finish_writing());
    let unsaved = tokio::select! {
        biased;
        unsaved = &mut saving => unsaved,
        () = tokio::time::sleep(SILENT_SAVING) => {
            write_stderr_line(t!(cli_strings::SAVING_HISTORY));
            saving.await
        }
    };
    for unsaved in unsaved {
        write_stderr_line(t!(
            cli_strings::HISTORY_END_NOT_SAVED,
            id = unsaved.logical_session_id,
            error = unsaved.error
        ));
    }
}

async fn local_main(
    args: Arguments,
    bridge_token: Option<String>,
    store: LocalEventStore,
) -> anyhow::Result<()> {
    if let Some(command) = args.command {
        return Box::pin(cli_commands::run(
            &store,
            command,
            args.session.cwd.as_deref(),
        ))
        .await;
    }
    if let Some(session) = &args.data.replay {
        let logical_session_id = find_session(&store, session).await?;
        return replay::run(&store, logical_session_id, args.data.after_seq.unwrap_or(0)).await;
    }

    let prompt = args.prompt.or(args.positional_prompt);
    let local_cwd = canonical_cwd(args.session.cwd.as_deref())?;
    let permissions_unused = prompt.is_none() && args.permissions.allow_something();
    let headless_posture = build_headless_posture(
        args.permissions.allow_write,
        args.permissions.allow_web,
        &args.permissions.allow_exec,
        args.permissions.dangerously_allow_all,
        &local_cwd,
    )?;

    if args.data.list_native {
        return list_native_sessions(&store, args.session.harness.as_deref(), &local_cwd).await;
    }

    let (resume_id, open_resume_picker) = parse_resume_arg(
        &store,
        &local_cwd,
        args.session.continue_latest,
        args.session.resume.as_deref(),
    )
    .await?;

    let cli_orchestration = session_orchestration(&store, args.tiers).await?;
    if permissions_unused {
        write_stderr_line(t!(cli_strings::PERMISSIONS_ONLY_WITH_PROMPT));
    }

    if prompt.is_none() && tui_app::should_use_fullscreen(args.session.plain) {
        return Box::pin(tui_app::run_app(tui_app::AppLaunch {
            store,
            local_cwd,
            folder_chosen: args.session.cwd.is_some(),
            harness_override: args.session.harness,
            model_override: args.session.model,
            resume_id,
            open_resume_picker,
            orchestration_override: cli_orchestration,
            bridge_host: args.hosted.bridge_host,
            bridge_token,
        }))
        .await;
    }

    let resume_id = if open_resume_picker {
        ensure!(
            prompt.is_none(),
            t!(cli_strings::NAME_A_SESSION).into_owned()
        );
        let Some(chosen) = choose_session(&store).await? else {
            return Ok(());
        };
        Some(chosen)
    } else {
        resume_id
    };
    let prompt = match prompt {
        Some(prompt) => Some(with_piped_input(prompt).await?),
        None => None,
    };
    let session = Box::pin(plain::launch::run(
        &store,
        PlainLaunch {
            cwd: args.session.cwd,
            harness: args.session.harness,
            model: args.session.model,
            resume_id,
            prompt,
            orchestration_override: cli_orchestration,
            bridge_host: args.hosted.bridge_host,
            bridge_token,
            headless_posture,
        },
    ));
    tokio::select! {
        result = session => result,
        () = termination_requested() => Err(anyhow!(t!(cli_strings::TERMINATED).into_owned())),
    }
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
        .ok_or_else(|| anyhow!(t!(cli_strings::NO_HARNESSES_CONFIGURED).to_string()))?;
    let harness = registry.harness(harness_id)?;
    let wire_cwd = harness.wire_cwd(local_cwd)?.to_owned();
    let mut connection = NativeConnection::launch(harness, local_cwd, false).await?;
    let listed = connection.list_sessions(&wire_cwd).await;
    connection.shutdown().await;
    native_session::write_native_list(&listed?)
}

fn build_headless_posture(
    allow_write: bool,
    allow_web: bool,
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
        allow_web,
        exec_rules,
        allow_all: dangerously_allow_all,
        workspace_root: Some(local_cwd.to_path_buf()),
    })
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
        Some(CHOOSE_FROM_LIST) => Ok((None, true)),
        Some(value) => Ok((Some(find_session(store, value).await?), false)),
    }
}

fn resolve_data_dir(data_dir: Option<PathBuf>) -> anyhow::Result<PathBuf> {
    match data_dir {
        Some(data_dir) => Ok(data_dir),
        None => default_data_dir(),
    }
}
