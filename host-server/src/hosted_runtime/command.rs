use std::collections::BTreeMap;
use std::path::Path;
#[cfg(feature = "cloud-catalog")]
use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

use acpc_core::native_delegation::{LaunchPlace, PreparedLaunch, prepare_launch};
use anyhow::{anyhow, ensure};
use rust_i18n::t;
use tokio::process::Command;
use uuid::Uuid;

use crate::hosted_runtime::config::RuntimeConfig;
use crate::hosted_runtime::strings::ROOTLESS_PODMAN_UNAVAILABLE;
#[cfg(feature = "cloud-catalog")]
use crate::hosted_runtime::workspace::WorkspaceLease;

#[cfg(feature = "cloud-catalog")]
struct WorkspaceMount {
    mount: PathBuf,
    cidfile: PathBuf,
}

pub(super) struct ContainerCommands {
    runtime: RuntimeConfig,
    name: String,
    #[cfg(feature = "cloud-catalog")]
    workspace: Option<WorkspaceMount>,
}

impl ContainerCommands {
    #[cfg(feature = "cloud-catalog")]
    pub(super) fn new(runtime: RuntimeConfig) -> Self {
        Self {
            runtime,
            name: format!("acpc-hosted-{}", Uuid::new_v4()),
            workspace: None,
        }
    }

    #[cfg(not(feature = "cloud-catalog"))]
    pub(super) fn new(runtime: RuntimeConfig) -> Self {
        Self {
            runtime,
            name: format!("acpc-hosted-{}", Uuid::new_v4()),
        }
    }

    #[cfg(feature = "cloud-catalog")]
    pub(super) fn with_workspace(mut self, lease: &WorkspaceLease) -> Self {
        let chat = lease.chat.to_string().chars().take(8).collect::<String>();
        let attempt = Uuid::new_v4()
            .to_string()
            .chars()
            .take(8)
            .collect::<String>();
        self.name = format!("acpc-ws-{chat}-{attempt}");
        self.workspace = Some(WorkspaceMount {
            mount: lease.mount.clone(),
            cidfile: lease.cidfile.clone(),
        });
        self
    }

    fn podman(&self) -> Command {
        let mut cli = Command::new(&self.runtime.podman);
        cli.env_clear()
            .args(["--remote=false", "--default-mounts-file=/dev/null"])
            .kill_on_drop(true);
        for name in ["HOME", "PATH", "XDG_RUNTIME_DIR"] {
            if let Some(value) = std::env::var_os(name) {
                cli.env(name, value);
            }
        }
        cli
    }

    pub(super) async fn require_rootless(&self) -> anyhow::Result<()> {
        let mut cli = self.podman();
        cli.args(["info", "--format", "{{.Host.Security.Rootless}}"]);
        let output = tokio::time::timeout(Duration::from_secs(10), cli.output())
            .await
            .map_err(|_| anyhow!(t!(ROOTLESS_PODMAN_UNAVAILABLE).to_string()))?
            .map_err(|_| anyhow!(t!(ROOTLESS_PODMAN_UNAVAILABLE).to_string()))?;
        let stdout = String::from_utf8(output.stdout)
            .map_err(|_| anyhow!(t!(ROOTLESS_PODMAN_UNAVAILABLE).to_string()))?;
        ensure!(
            output.status.success() && stdout.trim() == "true",
            t!(ROOTLESS_PODMAN_UNAVAILABLE).to_string()
        );
        Ok(())
    }

    #[cfg(feature = "cloud-catalog")]
    fn apply_workspace_args(&self, process: &mut Command) {
        if let Some(workspace) = &self.workspace {
            process
                .arg(format!(
                    "--volume={}:/workspace:rw,Z,nodev,nosuid,noexec",
                    workspace.mount.display()
                ))
                .arg("--cidfile")
                .arg(&workspace.cidfile);
        } else {
            process.arg("--tmpfs=/workspace:rw,nosuid,nodev,noexec,mode=1777,size=64m");
        }
    }

    #[cfg(not(feature = "cloud-catalog"))]
    fn apply_workspace_args(&self, process: &mut Command) {
        process.arg("--tmpfs=/workspace:rw,nosuid,nodev,noexec,mode=1777,size=64m");
    }

    pub(super) fn prepared_launch(&self) -> PreparedLaunch {
        prepare_launch(
            &self.runtime.command,
            &self.runtime.args,
            &BTreeMap::new(),
            LaunchPlace::Container,
        )
    }

    pub(super) fn launch(&self, prepared: &PreparedLaunch) -> Command {
        let mut process = self.podman();
        process.args([
            "run",
            "--rm",
            "--interactive",
            "--name",
            self.name.as_str(),
            "--label",
            "io.acpc.role=hosted",
            "--pull=never",
            "--userns=keep-id",
            "--network=none",
            "--http-proxy=false",
            "--log-driver=none",
            "--cap-drop=all",
            "--security-opt=no-new-privileges",
            "--read-only",
            "--read-only-tmpfs=false",
            "--image-volume=ignore",
            "--pids-limit=64",
            "--memory=512m",
            "--cpus=1",
            "--timeout=120",
            "--tmpfs=/tmp:rw,nosuid,nodev,noexec,mode=1777,size=64m",
        ]);
        self.apply_workspace_args(&mut process);
        process
            .arg("--label")
            .arg(format!("io.acpc.owner_pid={}", std::process::id()))
            .args(
                prepared
                    .env
                    .iter()
                    .map(|(name, value)| format!("--env={name}={value}")),
            );
        process.args([
            "--env=HOME=/tmp",
            "--workdir=/workspace",
            "--entrypoint",
            self.runtime.command.as_str(),
            self.runtime.image.as_str(),
        ]);
        process.args(&prepared.args);
        process
    }

    pub(super) async fn sweep_orphans(&self, workspace_root: Option<&Path>) {
        let mut cli = self.podman();
        cli.args([
            "ps",
            "--all",
            "--filter",
            "label=io.acpc.role=hosted",
            "--format",
            "{{.ID}} {{.Names}}",
        ])
        .stdin(Stdio::null())
        .stderr(Stdio::null());
        let output = tokio::time::timeout(Duration::from_secs(10), cli.output()).await;
        let Ok(Ok(output)) = output else { return };
        if !output.status.success() {
            return;
        }
        let Ok(listing) = String::from_utf8(output.stdout) else {
            return;
        };
        for line in listing.lines() {
            let mut fields = line.split_whitespace();
            let (Some(id), Some(name)) = (fields.next(), fields.next()) else {
                continue;
            };
            if !name.starts_with("acpc-hosted-")
                && !name.starts_with("acpc-ws-")
                && !name.starts_with("acpc-workspace-")
            {
                continue;
            }
            if self.container_orphaned(id).await {
                self.remove_exact(id).await;
            }
        }
        if let Some(root) = workspace_root {
            sweep_cidfiles(root).await;
        }
    }

    async fn container_orphaned(&self, id: &str) -> bool {
        let mut cli = self.podman();
        cli.args([
            "inspect",
            "--format",
            "{{json .Config.Labels}}|{{.State.Running}}",
            id,
        ])
        .stdin(Stdio::null())
        .stderr(Stdio::null());
        let output = tokio::time::timeout(Duration::from_secs(10), cli.output()).await;
        let Ok(Ok(output)) = output else { return false };
        if !output.status.success() {
            return false;
        }
        let Ok(inspected) = String::from_utf8(output.stdout) else {
            return false;
        };
        let Some((labels, running)) = inspected.trim().split_once('|') else {
            return false;
        };
        let running = running == "true";
        let labels = serde_json::from_str::<serde_json::Value>(labels).unwrap_or_default();
        let owner = labels
            .get("io.acpc.owner_pid")
            .and_then(serde_json::Value::as_str)
            .and_then(|pid| pid.parse::<u32>().ok());
        match owner {
            Some(pid) => !owner_alive(pid),
            None => !running,
        }
    }

    #[cfg(feature = "cloud-catalog")]
    pub(super) async fn remove(self) {
        if self.remove_by_cidfile().await {
            return;
        }
        self.remove_exact(&self.name).await;
    }

    #[cfg(not(feature = "cloud-catalog"))]
    pub(super) async fn remove(self) {
        self.remove_exact(&self.name).await;
    }

    #[cfg(feature = "cloud-catalog")]
    async fn remove_by_cidfile(&self) -> bool {
        let Some(workspace) = &self.workspace else {
            return false;
        };
        let path = &workspace.cidfile;
        let stored = tokio::fs::read_to_string(path).await;
        let _ = tokio::fs::remove_file(path).await;
        let Ok(id) = stored else { return true };
        let id = id.trim();
        if id.len() != 64
            || !id
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        {
            return true;
        }
        self.remove_exact(id).await;
        true
    }

    async fn remove_exact(&self, id: &str) {
        let mut cli = self.podman();
        cli.args(["rm", "--force", "--ignore", id])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let _ = tokio::time::timeout(Duration::from_secs(10), cli.output()).await;
    }
}

fn owner_alive(pid: u32) -> bool {
    pid == std::process::id() || Path::new("/proc").join(pid.to_string()).is_dir()
}

async fn sweep_cidfiles(root: &Path) {
    let Ok(mut entries) = tokio::fs::read_dir(root).await else {
        return;
    };
    while let Ok(Some(entry)) = entries.next_entry().await {
        if entry
            .path()
            .extension()
            .is_some_and(|extension| extension == "cid")
        {
            let _ = tokio::fs::remove_file(entry.path()).await;
        }
    }
}
