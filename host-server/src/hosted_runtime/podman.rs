use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

use anyhow::{anyhow, ensure};
use rust_i18n::t;
use tokio::process::Command;

use super::owner::{self, OWNER_LABEL};
use super::strings::{IMAGE_NOT_LOADED, ROOTLESS_PODMAN_UNAVAILABLE};

const NAME_PREFIXES: [&str; 3] = ["acpc-hosted-", "acpc-ws-", "acpc-workspace-"];
const LONGEST_ANSWER: Duration = Duration::from_secs(10);
const LONGEST_DOWNLOAD: Duration = Duration::from_secs(15 * 60);

#[derive(Clone)]
pub(super) struct Podman(PathBuf);

impl Podman {
    pub(super) fn at(program: PathBuf) -> Self {
        Self(program)
    }

    pub(super) fn command(&self) -> Command {
        let mut cli = Command::new(&self.0);
        cli.env_clear()
            .args([
                "--remote=false",
                "--events-backend=none",
                "--default-mounts-file=/dev/null",
            ])
            .kill_on_drop(true);
        for name in ["HOME", "PATH", "XDG_RUNTIME_DIR"] {
            if let Some(value) = std::env::var_os(name) {
                cli.env(name, value);
            }
        }
        cli
    }

    pub(super) async fn answer<const ARGS: usize>(&self, args: [&str; ARGS]) -> Option<String> {
        let mut cli = self.command();
        cli.args(args).stdin(Stdio::null()).stderr(Stdio::null());
        let output = tokio::time::timeout(LONGEST_ANSWER, cli.output())
            .await
            .ok()?
            .ok()?;
        output
            .status
            .success()
            .then(|| String::from_utf8(output.stdout).ok())?
    }

    pub(super) async fn require_rootless(&self) -> anyhow::Result<()> {
        let rootless = self
            .answer(["info", "--format", "{{.Host.Security.Rootless}}"])
            .await;
        ensure!(
            rootless.is_some_and(|answer| answer.trim() == "true"),
            t!(ROOTLESS_PODMAN_UNAVAILABLE).to_string()
        );
        Ok(())
    }

    pub(super) async fn has_image(&self, image: &str) -> bool {
        self.answer(["image", "exists", image]).await.is_some()
    }

    async fn image_id(&self, image: &str) -> Option<String> {
        self.answer(["image", "inspect", "--format", "{{.Id}}", image])
            .await
            .map(|id| id.trim().to_owned())
    }

    pub(super) async fn load_newest_image(&self, image: &str) -> anyhow::Result<()> {
        let before = self.image_id(image).await;
        let mut cli = self.command();
        cli.args(["pull", "--quiet", image]).stdin(Stdio::null());
        let failed = |reason: String| {
            anyhow!(t!(IMAGE_NOT_LOADED, image = image, reason = reason.trim()).into_owned())
        };
        let output = tokio::time::timeout(LONGEST_DOWNLOAD, cli.output())
            .await
            .map_err(|error| failed(error.to_string()))?
            .map_err(|error| failed(error.to_string()))?;
        ensure!(
            output.status.success(),
            failed(String::from_utf8_lossy(&output.stderr).into_owned())
        );
        if let Some(before) = before
            && self.image_id(image).await.as_ref() != Some(&before)
        {
            self.remove_image(&before).await;
        }
        Ok(())
    }

    pub(super) async fn remove_image(&self, image: &str) {
        self.answer(["image", "rm", image]).await;
    }

    pub(super) async fn remove_exact(&self, id: &str) {
        self.answer(["rm", "--force", "--ignore", id]).await;
    }

    pub(super) async fn remove_orphans(&self) {
        let listing = self
            .answer([
                "ps",
                "--all",
                "--filter",
                "label=io.acpc.role=hosted",
                "--format",
                "{{.ID}} {{.Names}}",
            ])
            .await
            .unwrap_or_default();
        for line in listing.lines() {
            let mut fields = line.split_whitespace();
            let (Some(id), Some(name)) = (fields.next(), fields.next()) else {
                continue;
            };
            let hosted = NAME_PREFIXES.iter().any(|prefix| name.starts_with(prefix));
            if hosted && self.container_orphaned(id).await {
                self.remove_exact(id).await;
            }
        }
    }

    async fn container_orphaned(&self, id: &str) -> bool {
        let inspected = self
            .answer([
                "inspect",
                "--format",
                "{{json .Config.Labels}}|{{.State.Status}}",
                id,
            ])
            .await;
        let Some((labels, status)) = inspected
            .as_deref()
            .and_then(|inspected| inspected.trim().split_once('|'))
        else {
            return false;
        };
        let labels = serde_json::from_str::<serde_json::Value>(labels).unwrap_or_default();
        match labels.get(OWNER_LABEL).and_then(serde_json::Value::as_str) {
            Some(owner) => !owner::is_alive(owner),
            None => status != "running",
        }
    }
}
