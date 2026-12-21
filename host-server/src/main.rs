rust_i18n::i18n!("locales");

mod parent_pipe;

use std::future::IntoFuture;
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
        help = "Write verbose structured diagnostic logs to this file (or set ACPC_LOG)"
    )]
    log_file: Option<PathBuf>,
    #[arg(
        long,
        help = "Trace raw redacted ACP wire frames into the acpc logs directory (or set ACPC_LOG_ACP=1)"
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
        help = "Stop the local host and its live sessions when the parent stdin pipe closes"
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
            "auth mode cannot be combined with local mode"
        );
        let hosted = open_hosted_auth(&auth_config, args.secret_chat_runtime.as_deref()).await?;
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, args.port)).await?;
        let address = listener.local_addr()?;
        println!("Listening: http://{address}");
        std::io::stdout().flush()?;
        axum::serve(
            listener,
            hosted_auth::router(hosted).into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await?;
        return Ok(());
    }
    let Some(workspace_root) = args.workspace_root else {
        bail!("local mode requires --workspace-root");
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
    let state = HostState::new(store, workspace_root, args.skills_dir, token, address);
    let parent = args
        .shutdown_on_stdin_eof
        .then(parent_pipe::watch)
        .transpose()?;
    println!("Listening: http://{address}");
    std::io::stdout().flush()?;
    let server = axum::serve(listener, router(state.clone()));
    if let Some(parent) = parent {
        tokio::select! {
            biased;
            result = parent => {
                state.stop_local_sessions().await;
                result??;
            }
            result = server.into_future() => {
                state.stop_local_sessions().await;
                result?;
            }
        }
    } else {
        server.await?;
    }
    Ok(())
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
    Err(anyhow!("secret chat hosting requires Linux"))
}

#[cfg(target_os = "linux")]
async fn check_hosted_runtime(path: &std::path::Path) -> anyhow::Result<()> {
    acpc_host_server::hosted_runtime::check(path).await?;
    println!("Hosted runtime ready");
    Ok(())
}

#[cfg(not(target_os = "linux"))]
async fn check_hosted_runtime(_: &std::path::Path) -> anyhow::Result<()> {
    Err(anyhow!("hosted runtime checks require Linux"))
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
            bail!("operator token line exceeds the length limit");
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
    let token = String::from_utf8(bytes).map_err(|_| anyhow!("operator token is invalid"))?;
    ensure!(
        token.len() == 64 && token.bytes().all(|byte| byte.is_ascii_hexdigit()),
        "operator token is invalid"
    );
    Ok(token)
}

async fn canonical_directory(path: &std::path::Path) -> anyhow::Result<PathBuf> {
    let path = tokio::fs::canonicalize(path).await?;
    ensure!(
        tokio::fs::metadata(&path).await?.is_dir(),
        "invalid workspace root"
    );
    Ok(path)
}
