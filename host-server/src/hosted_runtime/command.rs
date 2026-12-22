#[cfg(feature = "cloud-catalog")]
use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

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
    pub(super) fn new(runtime: RuntimeConfig) -> Self {
        Self {
            runtime,
            name: format!("acpc-hosted-{}", Uuid::new_v4()),
            #[cfg(feature = "cloud-catalog")]
            workspace: None,
        }
    }

    #[cfg(feature = "cloud-catalog")]
    pub(super) fn with_workspace(mut self, lease: &WorkspaceLease) -> Self {
        self.name = format!("acpc-workspace-{}", lease.chat);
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

    pub(super) fn launch(&self) -> Command {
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
        #[cfg(feature = "cloud-catalog")]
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
        #[cfg(not(feature = "cloud-catalog"))]
        process.arg("--tmpfs=/workspace:rw,nosuid,nodev,noexec,mode=1777,size=64m");
        process.args([
            "--env=HOME=/tmp",
            "--workdir=/workspace",
            "--entrypoint",
            self.runtime.command.as_str(),
            self.runtime.image.as_str(),
        ]);
        process.args(&self.runtime.args);
        process
    }

    pub(super) async fn remove(self) {
        #[cfg(feature = "cloud-catalog")]
        if let Some(workspace) = &self.workspace {
            let path = &workspace.cidfile;
            let stored = tokio::fs::read_to_string(path).await;
            let _ = tokio::fs::remove_file(path).await;
            let Ok(id) = stored else { return };
            let id = id.trim();
            if id.len() != 64
                || !id
                    .bytes()
                    .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
            {
                return;
            }
            self.remove_exact(id).await;
            return;
        }
        self.remove_exact(&self.name).await;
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
