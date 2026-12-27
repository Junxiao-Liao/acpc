use std::path::Path;

use rust_i18n::t;

#[cfg(feature = "hosted")]
pub(crate) async fn run_hosted(
    auth_config: &Path,
    secret_chat_runtime: Option<&Path>,
    web_app: Option<&Path>,
    port: u16,
) -> anyhow::Result<()> {
    use std::io::Write;
    use std::net::{Ipv4Addr, SocketAddr};

    use acpc_host_server::hosted_auth;
    use acpc_host_server::web_app::WebApp;
    use tokio::net::TcpListener;

    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let web_app = match web_app {
        Some(folder) => Some(WebApp::open(folder).await?),
        None => None,
    };
    let hosted = open_hosted_auth(auth_config, secret_chat_runtime).await?;
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).await?;
    let address = listener.local_addr()?;
    #[expect(
        clippy::print_stdout,
        reason = "hosted server readiness handshake parsed by caller"
    )]
    {
        println!("Listening: http://{address}");
    }
    std::io::stdout().flush()?;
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

#[cfg(not(feature = "hosted"))]
pub(crate) async fn run_hosted(
    _: &Path,
    _: Option<&Path>,
    _: Option<&Path>,
    _: u16,
) -> anyhow::Result<()> {
    Err(anyhow::anyhow!(
        t!(crate::cli_strings::HOSTED_FEATURES_NOT_ENABLED).to_string()
    ))
}

#[cfg(feature = "hosted")]
async fn open_hosted_auth(
    path: &Path,
    runtime: Option<&Path>,
) -> anyhow::Result<acpc_host_server::hosted_auth::HostedAuth> {
    match runtime {
        Some(runtime) => open_secret_chat_hosting(path, runtime).await,
        None => acpc_host_server::hosted_auth::HostedAuth::open(path).await,
    }
}

#[cfg(all(feature = "hosted", target_os = "linux"))]
async fn open_secret_chat_hosting(
    path: &Path,
    runtime: &Path,
) -> anyhow::Result<acpc_host_server::hosted_auth::HostedAuth> {
    acpc_host_server::hosted_auth::HostedAuth::open_with_secret_chats(path, runtime).await
}

#[cfg(all(feature = "hosted", not(target_os = "linux")))]
async fn open_secret_chat_hosting(
    _: &Path,
    _: &Path,
) -> anyhow::Result<acpc_host_server::hosted_auth::HostedAuth> {
    Err(anyhow::anyhow!(
        t!(crate::cli_strings::SECRET_CHAT_HOSTING_REQUIRES_LINUX).to_string()
    ))
}

#[cfg(all(feature = "hosted", target_os = "linux"))]
pub(crate) async fn check_hosted_runtime(path: &Path) -> anyhow::Result<()> {
    acpc_host_server::hosted_runtime::check(path).await?;
    #[expect(clippy::print_stdout, reason = "hosted runtime readiness CLI output")]
    {
        println!("{}", t!(crate::cli_strings::HOSTED_RUNTIME_READY));
    }
    Ok(())
}

#[cfg(all(feature = "hosted", not(target_os = "linux")))]
pub(crate) async fn check_hosted_runtime(_: &Path) -> anyhow::Result<()> {
    Err(anyhow::anyhow!(
        t!(crate::cli_strings::HOSTED_RUNTIME_CHECKS_REQUIRE_LINUX).to_string()
    ))
}

#[cfg(not(feature = "hosted"))]
pub(crate) async fn check_hosted_runtime(_: &Path) -> anyhow::Result<()> {
    Err(anyhow::anyhow!(
        t!(crate::cli_strings::HOSTED_FEATURES_NOT_ENABLED).to_string()
    ))
}
