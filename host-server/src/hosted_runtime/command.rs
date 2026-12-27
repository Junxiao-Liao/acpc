use std::collections::BTreeMap;
#[cfg(feature = "cloud-catalog")]
use std::path::Path;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use acpc_core::native_delegation::{LaunchPlace, PreparedLaunch, prepare_launch};
use anyhow::{anyhow, ensure};
use rust_i18n::t;
use tokio::process::Command;
use uuid::Uuid;

use crate::agent_gateway::{AgentPass, Door};
use crate::hosted_runtime::config::RuntimeConfig;
use crate::hosted_runtime::owner::{self, OWNER_LABEL};
use crate::hosted_runtime::strings::{OUT_OF_MEMORY, ROOTLESS_PODMAN_UNAVAILABLE};
#[cfg(feature = "cloud-catalog")]
use crate::hosted_runtime::workspace::WorkspaceLease;

const NAME_PREFIXES: [&str; 3] = ["acpc-hosted-", "acpc-ws-", "acpc-workspace-"];
const MEMORY_GIGABYTES: u32 = 2;
const DOOR_IN_CONTAINER: &str = "/run/acpc-gateway";
const RELAY_IN_CONTAINER: &str = "/run/acpc-relay";
const TIME_FOR_CAUSE_OF_LOSS: Duration = Duration::from_secs(5);

#[cfg(feature = "cloud-catalog")]
#[derive(Clone)]
struct WorkspaceMount {
    mount: PathBuf,
    cidfile: PathBuf,
}

#[derive(Clone)]
struct BehindDoor {
    door: Arc<Door>,
    relay: PathBuf,
    variables: Vec<(String, String)>,
}

#[derive(Clone)]
pub(super) struct ContainerCommands {
    runtime: RuntimeConfig,
    name: String,
    behind: Option<BehindDoor>,
    #[cfg(feature = "cloud-catalog")]
    workspace: Option<WorkspaceMount>,
}

impl ContainerCommands {
    #[cfg(feature = "cloud-catalog")]
    pub(super) fn new(runtime: RuntimeConfig) -> Self {
        Self {
            runtime,
            name: format!("acpc-hosted-{}", Uuid::new_v4()),
            behind: None,
            workspace: None,
        }
    }

    #[cfg(not(feature = "cloud-catalog"))]
    pub(super) fn new(runtime: RuntimeConfig) -> Self {
        Self {
            runtime,
            name: format!("acpc-hosted-{}", Uuid::new_v4()),
            behind: None,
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

    pub(super) fn pass(&self) -> anyhow::Result<AgentPass> {
        self.runtime.access.pass("access")
    }

    pub(super) fn behind(
        mut self,
        door: Door,
        variables: Vec<(String, String)>,
    ) -> anyhow::Result<Self> {
        self.behind = Some(BehindDoor {
            door: Arc::new(door),
            relay: std::env::current_exe()?,
            variables,
        });
        Ok(self)
    }

    fn apply_entry(&self, process: &mut Command) {
        let Some(behind) = &self.behind else {
            process.args(["--entrypoint", &self.runtime.command, &self.runtime.image]);
            return;
        };
        process
            .arg(format!(
                "--volume={}:{DOOR_IN_CONTAINER}:ro,z",
                behind.door.folder().display()
            ))
            .arg(format!(
                "--volume={}:{RELAY_IN_CONTAINER}:ro",
                behind.relay.display()
            ))
            .args(
                behind
                    .variables
                    .iter()
                    .map(|(name, value)| format!("--env={name}={value}")),
            )
            .args(["--entrypoint", RELAY_IN_CONTAINER, &self.runtime.image])
            .args(["--agent-relay", DOOR_IN_CONTAINER, "--"])
            .arg(&self.runtime.command);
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
            process.arg("--tmpfs=/workspace:rw,nosuid,nodev,noexec,mode=1777,size=1g");
        }
    }

    #[cfg(not(feature = "cloud-catalog"))]
    fn apply_workspace_args(&self, process: &mut Command) {
        process.arg("--tmpfs=/workspace:rw,nosuid,nodev,noexec,mode=1777,size=1g");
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
            "--pids-limit=1024",
            "--cpus=2",
            "--tmpfs=/tmp:rw,nosuid,nodev,noexec,mode=1777,size=1g",
        ]);
        self.apply_workspace_args(&mut process);
        process
            .arg(format!("--memory={MEMORY_GIGABYTES}g"))
            .arg("--label")
            .arg(format!("{OWNER_LABEL}={}", owner::this_process()))
            .args(
                prepared
                    .env
                    .iter()
                    .map(|(name, value)| format!("--env={name}={value}")),
            );
        process.args(["--env=HOME=/tmp", "--workdir=/workspace"]);
        self.apply_entry(&mut process);
        process.args(&prepared.args);
        process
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

    pub(super) fn cause_of_loss(&self) -> impl Future<Output = Option<String>> + Send + 'static {
        let commands = self.clone();
        let cause = async move {
            commands.answer(["wait", &commands.name]).await;
            let killed = commands
                .answer([
                    "inspect",
                    "--format",
                    "{{.State.OOMKilled}}",
                    &commands.name,
                ])
                .await?;
            (killed.trim() == "true")
                .then(|| t!(OUT_OF_MEMORY, gigabytes = MEMORY_GIGABYTES).into_owned())
        };
        async {
            tokio::time::timeout(TIME_FOR_CAUSE_OF_LOSS, cause)
                .await
                .ok()?
        }
    }

    async fn answer<const ARGS: usize>(&self, args: [&str; ARGS]) -> Option<String> {
        let mut cli = self.podman();
        cli.args(args).stdin(Stdio::null()).stderr(Stdio::null());
        let output = tokio::time::timeout(Duration::from_secs(10), cli.output())
            .await
            .ok()?
            .ok()?;
        output
            .status
            .success()
            .then(|| String::from_utf8(output.stdout).ok())?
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
        let Ok(id) = stored else { return false };
        let id = id.trim();
        if id.len() != 64
            || !id
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        {
            return false;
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

#[cfg(feature = "cloud-catalog")]
pub(super) async fn remove_cidfiles(root: &Path) {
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
