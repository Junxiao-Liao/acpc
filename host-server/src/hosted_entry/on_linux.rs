use std::io::Write;
use std::net::{Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use acpc_core::diagnostics::{LogFields, LogLevel, log};
use acpc_host_server::hosted_auth::{self, HostedAuth};
use acpc_host_server::server_folder::{self, ServerFolder};
use acpc_host_server::web_app::WebApp;
use rust_i18n::t;
use tokio::net::TcpListener;

use super::{Hosting, ServerCommand, run_hosted};

pub(super) async fn serve_hosted(hosting: Hosting) -> anyhow::Result<()> {
    install_tls_provider();
    let web_app = match &hosting.web_app {
        Some(folder) => Some(WebApp::open(folder).await?),
        None => None,
    };
    let hosted = open_hosted_auth(&hosting).await?;
    if let Some(folder) = hosting.server_folder {
        hosted.back_up_daily(ServerFolder::open(Some(folder))?);
    }
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, hosting.port)).await?;
    let address = listener.local_addr()?;
    #[expect(
        clippy::print_stdout,
        reason = "hosted server readiness handshake parsed by caller"
    )]
    {
        println!("Listening: http://{address}");
    }
    std::io::stdout().flush()?;
    log(
        LogLevel::Info,
        "server",
        "listening",
        address.to_string(),
        &LogFields::new(),
    );
    let (shutdown_started, shutdown_watch) = tokio::sync::watch::channel(false);
    let result = {
        let server = axum::serve(
            listener,
            hosted_auth::router(hosted.clone(), web_app)
                .into_make_service_with_connect_info::<SocketAddr>(),
        )
        .with_graceful_shutdown(async move {
            crate::shutdown_signal().await;
            shutdown_started.send_replace(true);
        })
        .into_future();
        tokio::pin!(server);
        tokio::select! {
            result = &mut server => result,
            _ = crate::force_shutdown_after(shutdown_watch) => Ok(()),
        }
    };
    hosted.shutdown().await;
    result?;
    Ok(())
}

pub(crate) async fn run_server_command(
    command: ServerCommand,
    folder: Option<PathBuf>,
) -> anyhow::Result<()> {
    let server = ServerFolder::open(folder.clone())?;
    install_tls_provider();
    match command {
        ServerCommand::SetUp { port } => Box::pin(server_folder::set_up(&server, port)).await,
        ServerCommand::Update => Box::pin(server_folder::update(&server)).await,
        ServerCommand::Restore(backup) => server_folder::restore(&server, &backup).await,
        ServerCommand::Serve => {
            let settings = server.settings().await?;
            run_hosted(Hosting {
                auth_config: server.auth_config(),
                agents_config: Some(server.agents_config()),
                web_app: Some(server.web_app()),
                port: settings.port,
                server_folder: Some(server.folder()),
            })
            .await
        }
    }
}

async fn open_hosted_auth(hosting: &Hosting) -> anyhow::Result<HostedAuth> {
    match &hosting.agents_config {
        Some(agents) => HostedAuth::open_with_secret_chats(&hosting.auth_config, agents).await,
        None => HostedAuth::open(&hosting.auth_config).await,
    }
}

pub(crate) async fn check_agents_config(path: &Path) -> anyhow::Result<()> {
    acpc_host_server::hosted_runtime::check(path).await?;
    #[expect(clippy::print_stdout, reason = "hosted runtime readiness CLI output")]
    {
        println!("{}", t!(crate::cli_strings::HOSTED_RUNTIME_READY));
    }
    Ok(())
}

pub(crate) async fn run_agent_relay(folder: &Path, command: &[String]) -> anyhow::Result<ExitCode> {
    acpc_host_server::agent_gateway::relay::run(folder, command).await
}

pub(crate) async fn check_health(port: u16) -> anyhow::Result<()> {
    acpc_host_server::health::check(port).await
}

pub(crate) async fn send_test_mail(auth_config: &Path, recipient: &str) -> anyhow::Result<()> {
    install_tls_provider();
    let sent = hosted_auth::send_test_mail(auth_config, recipient).await?;
    #[expect(clippy::print_stdout, reason = "result of a command")]
    {
        println!("{sent}");
    }
    Ok(())
}

fn install_tls_provider() {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
}
