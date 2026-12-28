use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

use acpc_core::private_fs::write_private_file;
use anyhow::ensure;
use rust_i18n::t;
use tokio::process::Command;

use super::strings::{SERVER_DOES_NOT_ANSWER, SERVICE_FAILED};
use super::{ServerFolder, ServerSettings, home};

pub(super) const SERVER: &str = "acpc-server.service";
pub(super) const TUNNEL: &str = "acpc-tunnel.service";
const LONGEST_START: Duration = Duration::from_secs(60);
const TIME_BETWEEN_LOOKS: Duration = Duration::from_millis(500);
const RESTARTS_OF_A_BROKEN_SERVER: u32 = 2;
const SERVER_TEXT: &str = include_str!("acpc-server.service");
const TUNNEL_TEXT: &str = include_str!("acpc-tunnel.service");

pub(super) struct Services(PathBuf);

impl Services {
    pub(super) fn find() -> anyhow::Result<Self> {
        Ok(Self(home()?.join(".config/systemd/user")))
    }

    pub(super) async fn install(
        &self,
        server: &ServerFolder,
        settings: ServerSettings,
    ) -> anyhow::Result<()> {
        std::fs::create_dir_all(&self.0)?;
        let folder = server.path().display().to_string().replace('%', "%%");
        let write = |name: &str, text: &str| {
            let text = text.replace("{folder}", &folder);
            write_private_file(&self.0.join(name), text.as_bytes())
        };
        write(SERVER, SERVER_TEXT)?;
        if settings.has_tunnel {
            write(TUNNEL, TUNNEL_TEXT)?;
        } else if self.0.join(TUNNEL).exists() {
            ask(&["disable", "--now", TUNNEL]).await?;
            std::fs::remove_file(self.0.join(TUNNEL))?;
        }
        ask(&["daemon-reload"]).await?;
        ask(&["enable", SERVER]).await?;
        ask(&["restart", SERVER]).await?;
        if settings.has_tunnel {
            ask(&["enable", TUNNEL]).await?;
            ask(&["restart", TUNNEL]).await?;
        }
        Ok(())
    }

    pub(super) async fn start(&self, name: &str) -> anyhow::Result<()> {
        ask(&["restart", name]).await.map(drop)
    }

    pub(super) async fn stop(&self, name: &str) -> anyhow::Result<()> {
        ask(&["stop", name]).await.map(drop)
    }

    pub(super) async fn wait_for_server(&self, port: u16) -> anyhow::Result<()> {
        let answers = async {
            while crate::health::check(port).await.is_err() {
                if restarts_of(SERVER).await? >= RESTARTS_OF_A_BROKEN_SERVER {
                    return Ok(false);
                }
                tokio::time::sleep(TIME_BETWEEN_LOOKS).await;
            }
            anyhow::Ok(true)
        };
        let answers = tokio::time::timeout(LONGEST_START, answers).await;
        ensure!(
            answers.unwrap_or(Ok(false))?,
            t!(SERVER_DOES_NOT_ANSWER).into_owned()
        );
        Ok(())
    }
}

pub(super) async fn start_message_bus() {
    drop(ask(&["start", "dbus.socket"]).await);
}

async fn restarts_of(name: &str) -> anyhow::Result<u32> {
    let answer = ask(&["show", "--property=NRestarts", "--value", name]).await?;
    Ok(answer.trim().parse().unwrap_or(0))
}

async fn ask(args: &[&str]) -> anyhow::Result<String> {
    let output = Command::new("systemctl")
        .arg("--user")
        .args(args)
        .stdin(Stdio::null())
        .output()
        .await?;
    let reason = String::from_utf8_lossy(&output.stderr);
    ensure!(
        output.status.success(),
        t!(
            SERVICE_FAILED,
            command = args.join(" "),
            reason = reason.trim()
        )
        .into_owned()
    );
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}
