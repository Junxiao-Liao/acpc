rust_i18n::i18n!("locales");

mod cli_strings;
mod hosted_entry;
mod parent_pipe;

use std::io::Read;
use std::io::Write;
use std::net::Ipv4Addr;
use std::path::PathBuf;
use std::process::ExitCode;

use acpc_core::default_data_dir;
use acpc_core::diagnostics::{
    LONGEST_CPU_PROFILE_SECONDS, LogFields, SavedCpuProfile, finish_cpu_profile, log_error,
    start_cpu_profile,
};
use acpc_core::local_events::LocalEventStore;
use acpc_core::orchestration::remove_leftover_directories_in_background;
use acpc_host_server::{HostState, router};
use anyhow::{anyhow, bail, ensure};
use clap::{Args, Parser};
use rust_i18n::t;

use cli_strings::{
    ABOUT, AFTER_HELP, AUTH_MODE_CANNOT_COMBINE_LOCAL, CPU_PROFILE_FAILED, CPU_PROFILE_SAVED,
    GROUP_HOSTED, GROUP_LOCAL, GROUP_SERVER, HELP_AGENTS_CONFIG, HELP_AUTH_CONFIG,
    HELP_CHECK_AGENTS_CONFIG, HELP_CHECK_HEALTH, HELP_CPU_PROFILE, HELP_DATA_DIR,
    HELP_HASH_PASSWORD, HELP_LOG_FILE, HELP_PORT, HELP_RESTORE, HELP_SERVE, HELP_SERVER_FOLDER,
    HELP_SETUP, HELP_SHUTDOWN_ON_STDIN_EOF, HELP_SKILLS_DIR, HELP_TRACE_ACP, HELP_UPDATE,
    HELP_WEB_APP, HELP_WORKSPACE_ROOT, INVALID_WORKSPACE_ROOT, LOCAL_MODE_REQUIRES_WORKSPACE_ROOT,
    OPERATOR_TOKEN_INVALID, OPERATOR_TOKEN_LINE_TOO_LONG,
};
use tokio::net::TcpListener;

#[derive(Parser)]
#[command(
    name = "acpc-host",
    version,
    about = t!(ABOUT).into_owned(),
    after_help = t!(AFTER_HELP).into_owned()
)]
struct Arguments {
    #[arg(long, value_name = "NUMBER", default_value_t = 0, help = t!(HELP_PORT).into_owned())]
    port: u16,
    #[arg(long, value_name = "FILE", help = t!(HELP_LOG_FILE).into_owned())]
    log_file: Option<PathBuf>,
    #[arg(long, help = t!(HELP_TRACE_ACP).into_owned())]
    trace_acp: bool,
    #[command(flatten, next_help_heading = t!(GROUP_SERVER).into_owned())]
    server: ServerArguments,
    #[command(flatten, next_help_heading = t!(GROUP_LOCAL).into_owned())]
    local: LocalArguments,
    #[command(flatten, next_help_heading = t!(GROUP_HOSTED).into_owned())]
    hosted: HostedArguments,
}

#[derive(Args)]
struct ServerArguments {
    #[arg(long, group = "server_command", help = t!(HELP_SETUP).into_owned())]
    setup: bool,
    #[arg(long, group = "server_command", conflicts_with = "port", help = t!(HELP_SERVE).into_owned())]
    serve: bool,
    #[arg(long, group = "server_command", conflicts_with = "port", help = t!(HELP_UPDATE).into_owned())]
    update: bool,
    #[arg(
        long,
        value_name = "FILE",
        group = "server_command",
        conflicts_with = "port",
        help = t!(HELP_RESTORE).into_owned()
    )]
    restore: Option<PathBuf>,
    #[arg(
        long,
        value_name = "FOLDER",
        requires = "server_command",
        help = t!(HELP_SERVER_FOLDER).into_owned()
    )]
    server_folder: Option<PathBuf>,
}

impl ServerArguments {
    fn command(&self, port: u16) -> Option<hosted_entry::ServerCommand> {
        use hosted_entry::ServerCommand;
        match self {
            Self { setup: true, .. } => Some(ServerCommand::SetUp {
                port: (port != 0).then_some(port),
            }),
            Self { serve: true, .. } => Some(ServerCommand::Serve),
            Self { update: true, .. } => Some(ServerCommand::Update),
            Self { restore, .. } => restore.clone().map(ServerCommand::Restore),
        }
    }
}

#[derive(Args)]
struct LocalArguments {
    #[arg(long, value_name = "FOLDER", help = t!(HELP_WORKSPACE_ROOT).into_owned())]
    workspace_root: Option<PathBuf>,
    #[arg(long, value_name = "FOLDER", help = t!(HELP_DATA_DIR).into_owned())]
    data_dir: Option<PathBuf>,
    #[arg(long, value_name = "FOLDER", help = t!(HELP_SKILLS_DIR).into_owned())]
    skills_dir: Option<PathBuf>,
    #[arg(
        long,
        requires = "workspace_root",
        conflicts_with_all = ["auth_config", "check_agents_config"],
        help = t!(HELP_SHUTDOWN_ON_STDIN_EOF).into_owned()
    )]
    shutdown_on_stdin_eof: bool,
    #[arg(
        long,
        value_name = "SECONDS",
        requires = "workspace_root",
        value_parser = clap::value_parser!(u16).range(1..=i64::from(LONGEST_CPU_PROFILE_SECONDS)),
        help = t!(HELP_CPU_PROFILE).into_owned()
    )]
    cpu_profile: Option<u16>,
}

#[derive(Args)]
struct HostedArguments {
    #[arg(long, value_name = "FILE", help = t!(HELP_AUTH_CONFIG).into_owned())]
    auth_config: Option<PathBuf>,
    #[arg(
        long,
        value_name = "FOLDER",
        requires = "auth_config",
        help = t!(HELP_WEB_APP).into_owned()
    )]
    web_app: Option<PathBuf>,
    #[arg(
        long,
        value_name = "FILE",
        requires = "auth_config",
        help = t!(HELP_AGENTS_CONFIG).into_owned()
    )]
    agents_config: Option<PathBuf>,
    #[arg(long, exclusive = true, help = t!(HELP_HASH_PASSWORD).into_owned())]
    hash_password: bool,
    #[arg(
        long,
        value_name = "FILE",
        conflicts_with_all = ["auth_config", "data_dir", "workspace_root", "port", "agents_config"],
        help = t!(HELP_CHECK_AGENTS_CONFIG).into_owned()
    )]
    check_agents_config: Option<PathBuf>,
    #[arg(
        long,
        value_name = "PORT",
        exclusive = true,
        help = t!(HELP_CHECK_HEALTH).into_owned()
    )]
    check_health: Option<u16>,
    #[arg(long, value_name = "FOLDER", hide = true)]
    agent_relay: Option<PathBuf>,
    #[arg(last = true, hide = true, requires = "agent_relay")]
    agent_command: Vec<String>,
}

#[cfg(target_env = "musl")]
#[global_allocator]
static MEMORY: mimalloc::MiMalloc = mimalloc::MiMalloc;

const PROGRAM: &str = "acpc-host";

#[tokio::main]
async fn main() -> anyhow::Result<ExitCode> {
    acpc_core::diagnostics::program_starts();
    let raw_args = std::env::args().skip(1).collect::<Vec<_>>();
    if let Some(outcome) = acpc_core::worker_process::run_if_requested(PROGRAM, &raw_args).await {
        return outcome.map(|()| ExitCode::SUCCESS);
    }
    let args = Arguments::parse();
    if let Some(folder) = args.hosted.agent_relay {
        return hosted_entry::run_agent_relay(&folder, &args.hosted.agent_command).await;
    }
    Box::pin(run(args)).await.map(|()| ExitCode::SUCCESS)
}

async fn run(args: Arguments) -> anyhow::Result<()> {
    if let Some(command) = args.server.command(args.port) {
        hosted_entry::start_log(args.log_file, args.trace_acp)?;
        return hosted_entry::run_server_command(command, args.server.server_folder).await;
    }
    if let Some(config) = args.hosted.check_agents_config {
        return hosted_entry::check_agents_config(&config).await;
    }
    if let Some(port) = args.hosted.check_health {
        return hosted_entry::check_health(port).await;
    }
    if args.hosted.hash_password {
        return hosted_entry::print_password_hash();
    }
    if let Some(auth_config) = args.hosted.auth_config {
        ensure!(
            args.local.data_dir.is_none() && args.local.workspace_root.is_none(),
            t!(AUTH_MODE_CANNOT_COMBINE_LOCAL).to_string()
        );
        hosted_entry::start_log(args.log_file, args.trace_acp)?;
        return hosted_entry::run_hosted(hosted_entry::Hosting {
            auth_config,
            agents_config: args.hosted.agents_config,
            web_app: args.hosted.web_app,
            port: args.port,
            server_folder: None,
        })
        .await;
    }
    let Some(workspace_root) = args.local.workspace_root else {
        bail!(t!(LOCAL_MODE_REQUIRES_WORKSPACE_ROOT).to_string());
    };
    let data_dir = match args.local.data_dir {
        Some(path) => path,
        None => default_data_dir()?,
    };
    acpc_core::diagnostics::initialize_from_environment(
        PROGRAM,
        Some(data_dir.clone()),
        args.log_file,
        args.trace_acp,
    );
    if let Some(seconds) = args.local.cpu_profile {
        let saved = start_cpu_profile(seconds)?;
        tokio::spawn(async move {
            if let Ok(saved) = saved.await {
                show_cpu_profile(&saved);
            }
        });
    }
    let served = Box::pin(serve_this_computer(LocalHost {
        port: args.port,
        workspace_root,
        data_dir,
        skills_dir: args.local.skills_dir,
        shutdown_on_stdin_eof: args.local.shutdown_on_stdin_eof,
    }))
    .await;
    if let Some(saved) = finish_cpu_profile().await {
        show_cpu_profile(&saved);
    }
    acpc_core::diagnostics::finish_log().await;
    served
}

fn show_cpu_profile(saved: &SavedCpuProfile) {
    let line = match saved {
        Ok(path) => t!(CPU_PROFILE_SAVED, path = path.display()),
        Err(error) => t!(CPU_PROFILE_FAILED, error = format!("{error:#}")),
    };
    let _ = writeln!(std::io::stderr(), "{line}");
}

struct LocalHost {
    port: u16,
    workspace_root: PathBuf,
    data_dir: PathBuf,
    skills_dir: Option<PathBuf>,
    shutdown_on_stdin_eof: bool,
}

async fn serve_this_computer(host: LocalHost) -> anyhow::Result<()> {
    let token = read_operator_token()?;
    acpc_core::diagnostics::register_secret(&token);
    let workspace_root = canonical_directory(&host.workspace_root).await?;
    let store = LocalEventStore::open(&host.data_dir).await?;
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, host.port)).await?;
    let address = listener.local_addr()?;
    let state = HostState::new(
        store.clone(),
        workspace_root,
        host.skills_dir,
        token,
        address,
    );
    let parent = host
        .shutdown_on_stdin_eof
        .then(parent_pipe::watch)
        .transpose()?;
    #[expect(
        clippy::print_stdout,
        reason = "local server readiness handshake parsed by launcher"
    )]
    {
        println!("Listening: http://{address}");
    }
    std::io::stdout().flush()?;
    acpc_core::diagnostics::program_is_ready();
    let retention = store.spawn_retention_maintenance();
    remove_leftover_directories_in_background();
    let (cause_tx, cause_rx) = tokio::sync::oneshot::channel();
    let (shutdown_started, shutdown_watch) = tokio::sync::watch::channel(false);
    let result = {
        let server = axum::serve(listener, router(state.clone()))
            .with_graceful_shutdown(local_shutdown_trigger(parent, cause_tx, shutdown_started))
            .into_future();
        tokio::pin!(server);
        tokio::select! {
            result = &mut server => result,
            _ = force_shutdown_after(shutdown_watch) => Ok(()),
        }
    };
    state.stop_local_sessions().await;
    retention.abort();
    let _ = retention.await;
    for unsaved in store.finish_writing().await {
        log_error(
            "local_db",
            "history_end_not_saved",
            unsaved.error,
            &LogFields::new().session(unsaved.logical_session_id.to_string()),
        );
    }
    result?;
    if let Ok(Some(Err(error))) = cause_rx.await {
        return Err(error.into());
    }
    Ok(())
}

async fn local_shutdown_trigger(
    parent: Option<tokio::sync::oneshot::Receiver<std::io::Result<()>>>,
    cause: tokio::sync::oneshot::Sender<Option<std::io::Result<()>>>,
    shutdown_started: tokio::sync::watch::Sender<bool>,
) {
    let value = match parent {
        Some(parent) => {
            tokio::select! {
                biased;
                _ = shutdown_signal() => None,
                result = parent => Some(result.unwrap_or(Ok(()))),
            }
        }
        None => {
            shutdown_signal().await;
            None
        }
    };
    shutdown_started.send_replace(true);
    let _ = cause.send(value);
}

async fn force_shutdown_after(mut shutdown: tokio::sync::watch::Receiver<bool>) {
    while !*shutdown.borrow() {
        if shutdown.changed().await.is_err() {
            std::future::pending::<()>().await;
        }
    }
    tokio::time::sleep(std::time::Duration::from_secs(10)).await;
}

#[cfg(unix)]
async fn shutdown_signal() {
    if let Ok(mut terminate) =
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
    {
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {}
            _ = terminate.recv() => {}
        }
    } else {
        let _ = tokio::signal::ctrl_c().await;
    }
}

#[cfg(not(unix))]
async fn shutdown_signal() {
    let _ = tokio::signal::ctrl_c().await;
}

fn read_operator_token() -> anyhow::Result<String> {
    let stdin = std::io::stdin();
    let mut input = stdin.lock();
    let mut bytes = Vec::new();
    loop {
        let mut byte = [0_u8; 1];
        let read = input.read(&mut byte)?;
        if read == 0 {
            break;
        }
        bytes.push(byte[0]);
        if bytes.len() > 66 {
            bail!(t!(OPERATOR_TOKEN_LINE_TOO_LONG).to_string());
        }
        if byte[0] == b'\n' {
            break;
        }
    }
    if bytes.last() == Some(&b'\n') {
        bytes.pop();
    }
    if bytes.last() == Some(&b'\r') {
        bytes.pop();
    }
    let token =
        String::from_utf8(bytes).map_err(|_| anyhow!(t!(OPERATOR_TOKEN_INVALID).to_string()))?;
    ensure!(
        token.len() == 64 && token.bytes().all(|byte| byte.is_ascii_hexdigit()),
        t!(OPERATOR_TOKEN_INVALID).to_string()
    );
    Ok(token)
}

async fn canonical_directory(path: &std::path::Path) -> anyhow::Result<PathBuf> {
    let path = acpc_core::real_path::real_path(path).await?;
    ensure!(
        tokio::fs::metadata(&path).await?.is_dir(),
        t!(INVALID_WORKSPACE_ROOT).to_string()
    );
    Ok(path)
}
