use std::net::Ipv4Addr;
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::{ExitCode, ExitStatus};

use anyhow::Context;
use rust_i18n::t;
use tokio::net::{TcpListener, TcpStream, UnixStream};
use tokio::process::Command;

use super::door::Door;
use super::strings::RELAY_COMMAND_MISSING;

const PROXY_VARIABLES: [&str; 4] = ["HTTP_PROXY", "HTTPS_PROXY", "http_proxy", "https_proxy"];
const NO_PROXY_VARIABLES: [&str; 2] = ["NO_PROXY", "no_proxy"];
const AFTER_SIGNAL: i32 = 128;
const THIS_CONTAINER: &str = "127.0.0.1,localhost,::1";
const CERTIFICATE_VARIABLES: [&str; 5] = [
    "SSL_CERT_FILE",
    "NODE_EXTRA_CA_CERTS",
    "CURL_CA_BUNDLE",
    "REQUESTS_CA_BUNDLE",
    "GIT_SSL_CAINFO",
];

pub async fn run(folder: &Path, command: &[String]) -> anyhow::Result<ExitCode> {
    let (program, arguments) = command
        .split_first()
        .with_context(|| t!(RELAY_COMMAND_MISSING).into_owned())?;
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
    let proxy = format!("http://{}", listener.local_addr()?);
    let socket = Door::socket_in(folder);
    let certificate = Door::certificate_in(folder);
    let passing_on = tokio::spawn(async move {
        while let Ok((visitor, _)) = listener.accept().await {
            tokio::spawn(pass_on(visitor, socket.clone()));
        }
    });
    let ended = Command::new(program)
        .args(arguments)
        .envs(PROXY_VARIABLES.map(|name| (name, &proxy)))
        .envs(NO_PROXY_VARIABLES.map(|name| (name, THIS_CONTAINER)))
        .envs(CERTIFICATE_VARIABLES.map(|name| (name, &certificate)))
        .status()
        .await;
    passing_on.abort();
    Ok(same_end(ended?))
}

fn same_end(ended: ExitStatus) -> ExitCode {
    let code = ended
        .code()
        .or_else(|| ended.signal().map(|signal| AFTER_SIGNAL + signal))
        .and_then(|code| u8::try_from(code).ok());
    code.map_or(ExitCode::FAILURE, ExitCode::from)
}

async fn pass_on(mut visitor: TcpStream, socket: PathBuf) -> std::io::Result<()> {
    let mut gateway = UnixStream::connect(socket).await?;
    tokio::io::copy_bidirectional(&mut visitor, &mut gateway).await?;
    Ok(())
}
