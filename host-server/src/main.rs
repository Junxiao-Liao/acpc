rust_i18n::i18n!("locales");

mod cli_strings;
mod parent_pipe;

use std::io::Read;
use std::io::Write;
use std::net::{Ipv4Addr, SocketAddr};
use std::path::PathBuf;

use acpc_core::default_data_dir;
use acpc_core::local_events::LocalEventStore;
use acpc_host_server::hosted_auth::{self, HostedAuth};
use acpc_host_server::{HostState, router};
use anyhow::{anyhow, bail, ensure};
use clap::Parser;
use rust_i18n::t;

use cli_strings::{
    AUTH_MODE_CANNOT_COMBINE_LOCAL, HELP_LOG_FILE, HELP_SHUTDOWN_ON_STDIN_EOF, HELP_TRACE_ACP,
    INVALID_WORKSPACE_ROOT, LOCAL_MODE_REQUIRES_WORKSPACE_ROOT, OPERATOR_TOKEN_INVALID,
    OPERATOR_TOKEN_LINE_TOO_LONG,
};
use tokio::net::TcpListener;

#[derive(Parser)]
struct Arguments {
    #[arg(long)]
    auth_config: Option<PathBuf>,
    #[arg(long)]
    data_dir: Option<PathBuf>,
    #[arg(
        long,
        value_name = "PATH",
        help = t!(HELP_LOG_FILE).into_owned()
    )]
    log_file: Option<PathBuf>,
    #[arg(
        long,
        help = t!(HELP_TRACE_ACP).into_owned()
    )]
    trace_acp: bool,
    #[arg(long)]
    workspace_root: Option<PathBuf>,
    #[arg(long)]
    skills_dir: Option<PathBuf>,
    #[arg(long, default_value_t = 0)]
    port: u16,
    #[arg(
        long,
        requires = "workspace_root",
        conflicts_with_all = ["auth_config", "check_hosted_runtime"],
        help = t!(HELP_SHUTDOWN_ON_STDIN_EOF).into_owned()
    )]
    shutdown_on_stdin_eof: bool,
    #[arg(long, requires = "auth_config")]
    secret_chat_runtime: Option<PathBuf>,
    #[arg(long, conflicts_with_all = ["auth_config", "data_dir", "workspace_root", "port", "secret_chat_runtime"])]
    check_hosted_runtime: Option<PathBuf>,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let args = Arguments::parse();
    if let Some(config) = args.check_hosted_runtime {
        return check_hosted_runtime(&config).await;
    }
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    if let Some(auth_config) = args.auth_config {
        ensure!(
            args.data_dir.is_none() && args.workspace_root.is_none(),
            t!(AUTH_MODE_CANNOT_COMBINE_LOCAL).to_string()
        );
        let hosted = open_hosted_auth(&auth_config, args.secret_chat_runtime.as_deref()).await?;
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, args.port)).await?;
        let address = listener.local_addr()?;
        println!("Listening: http://{address}");
        std::io::stdout().flush()?;
        let (shutdown_started, shutdown_watch) = tokio::sync::watch::channel(false);
        let result = {
            let server = axum::serve(
                listener,
                hosted_auth::router(hosted.clone())
                    .into_make_service_with_connect_info::<SocketAddr>(),
            )
            .with_graceful_shutdown(async move {
                shutdown_signal().await;
                shutdown_started.send_replace(true);
            });
            tokio::pin!(server);
            tokio::select! {
                result = &mut server => result,
                _ = force_shutdown_after(shutdown_watch) => Ok(()),
            }
        };
        hosted.shutdown().await;
        result?;
        return Ok(());
    }
    let Some(workspace_root) = args.workspace_root else {
        bail!(t!(LOCAL_MODE_REQUIRES_WORKSPACE_ROOT).to_string());
    };
    let data_dir = match args.data_dir {
        Some(path) => path,
        None => default_data_dir()?,
    };
    acpc_core::diagnostics::initialize_from_environment(
        data_dir.clone(),
        args.log_file.clone(),
        args.trace_acp,
    );
    let token = read_operator_token()?;
    acpc_core::diagnostics::register_secret(&token);
    let workspace_root = canonical_directory(&workspace_root).await?;
    let store = LocalEventStore::open(&data_dir).await?;
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, args.port)).await?;
    let address = listener.local_addr()?;
    let state = HostState::new(
        store.clone(),
        workspace_root,
        args.skills_dir,
        token,
        address,
    );
    let parent = args
        .shutdown_on_stdin_eof
        .then(parent_pipe::watch)
        .transpose()?;
    println!("Listening: http://{address}");
    std::io::stdout().flush()?;
    let retention = store.spawn_retention_maintenance();
    let (cause_tx, cause_rx) = tokio::sync::oneshot::channel();
    let (shutdown_started, shutdown_watch) = tokio::sync::watch::channel(false);
    let result = {
        let server = axum::serve(listener, router(state.clone()))
            .with_graceful_shutdown(local_shutdown_trigger(parent, cause_tx, shutdown_started));
        tokio::pin!(server);
        tokio::select! {
            result = &mut server => result,
            _ = force_shutdown_after(shutdown_watch) => Ok(()),
        }
    };
    state.stop_local_sessions().await;
    retention.abort();
    let _ = retention.await;
    store.checkpoint_wal().await;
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

async fn shutdown_signal() {
    #[cfg(unix)]
    {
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
    {
        let _ = tokio::signal::ctrl_c().await;
    }
}

async fn open_hosted_auth(
    path: &std::path::Path,
    runtime: Option<&std::path::Path>,
) -> anyhow::Result<HostedAuth> {
    match runtime {
        Some(runtime) => open_secret_chat_hosting(path, runtime).await,
        None => HostedAuth::open(path).await,
    }
}

#[cfg(not(target_os = "linux"))]
use cli_strings::HOSTED_RUNTIME_CHECKS_REQUIRE_LINUX;
#[cfg(target_os = "linux")]
use cli_strings::HOSTED_RUNTIME_READY;
#[cfg(not(target_os = "linux"))]
use cli_strings::SECRET_CHAT_HOSTING_REQUIRES_LINUX;

#[cfg(target_os = "linux")]
async fn open_secret_chat_hosting(
    path: &std::path::Path,
    runtime: &std::path::Path,
) -> anyhow::Result<HostedAuth> {
    HostedAuth::open_with_secret_chats(path, runtime).await
}

#[cfg(not(target_os = "linux"))]
async fn open_secret_chat_hosting(
    _: &std::path::Path,
    _: &std::path::Path,
) -> anyhow::Result<HostedAuth> {
    Err(anyhow!(t!(SECRET_CHAT_HOSTING_REQUIRES_LINUX).to_string()))
}

#[cfg(target_os = "linux")]
async fn check_hosted_runtime(path: &std::path::Path) -> anyhow::Result<()> {
    acpc_host_server::hosted_runtime::check(path).await?;
    println!("{}", t!(HOSTED_RUNTIME_READY));
    Ok(())
}

#[cfg(not(target_os = "linux"))]
async fn check_hosted_runtime(_: &std::path::Path) -> anyhow::Result<()> {
    Err(anyhow!(t!(HOSTED_RUNTIME_CHECKS_REQUIRE_LINUX).to_string()))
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
    let path = tokio::fs::canonicalize(path).await?;
    ensure!(
        tokio::fs::metadata(&path).await?.is_dir(),
        t!(INVALID_WORKSPACE_ROOT).to_string()
    );
    Ok(path)
}
