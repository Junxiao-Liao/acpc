use std::process::Stdio;
use std::time::Duration;

use anyhow::{anyhow, ensure};
use tokio::process::Command;
use uuid::Uuid;

use crate::hosted_runtime::config::RuntimeConfig;

pub(super) struct ContainerCommands {
    runtime: RuntimeConfig,
    name: String,
}

impl ContainerCommands {
    pub(super) fn new(runtime: RuntimeConfig) -> Self {
        Self {
            runtime,
            name: format!("acpc-hosted-{}", Uuid::new_v4()),
        }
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
            .map_err(|_| anyhow!("rootless Podman is unavailable"))?
            .map_err(|_| anyhow!("rootless Podman is unavailable"))?;
        let stdout = String::from_utf8(output.stdout)
            .map_err(|_| anyhow!("rootless Podman is unavailable"))?;
        ensure!(
            output.status.success() && stdout.trim() == "true",
            "rootless Podman is unavailable"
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
            "--tmpfs=/workspace:rw,nosuid,nodev,noexec,mode=1777,size=64m",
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
        let mut cli = self.podman();
        cli.args(["rm", "--force", "--ignore", self.name.as_str()])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let _ = tokio::time::timeout(Duration::from_secs(10), cli.output()).await;
    }
}
