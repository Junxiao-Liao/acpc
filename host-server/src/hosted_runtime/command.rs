use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use acpc_core::native_delegation::{LaunchPlace, PreparedLaunch, prepare_launch};
use rust_i18n::t;
use tokio::process::Command;
use uuid::Uuid;

use crate::agent_gateway::{AgentAccess, AgentPass, Door};
use crate::hosted_runtime::agent_folder::AgentFolder;
use crate::hosted_runtime::owner::{self, OWNER_LABEL};
use crate::hosted_runtime::podman::Podman;
use crate::hosted_runtime::strings::OUT_OF_MEMORY;
use crate::hosted_runtime::target::Target;
use crate::hosted_runtime::workspace::WorkspaceLease;
use crate::server_space::{BYTES_PER_MB, Room, SizeWatch, WatchedFolder};

const DOOR_IN_CONTAINER: &str = "/run/acpc-gateway";
const HARNESS_IN_CONTAINER: &str = "/opt/harness";
const RELAY_IN_CONTAINER: &str = "/run/acpc-relay";
const TIME_FOR_CAUSE_OF_LOSS: Duration = Duration::from_secs(5);

#[derive(Clone)]
struct WorkspaceMount {
    mount: PathBuf,
    cidfile: PathBuf,
    most_bytes: u64,
    is_full: bool,
}

#[derive(Clone)]
struct BehindDoor {
    door: Arc<Door>,
    relay: PathBuf,
    variables: Vec<(String, String)>,
}

#[derive(Clone)]
pub(super) struct ContainerCommands {
    podman: Podman,
    target: Target,
    access: AgentAccess,
    folder: Arc<AgentFolder>,
    name: String,
    behind: Option<BehindDoor>,
    workspace: Option<WorkspaceMount>,
    size_watch: Option<SizeWatch>,
}

impl ContainerCommands {
    pub(super) fn new(
        podman: Podman,
        target: Target,
        model: Option<&str>,
        folder: AgentFolder,
    ) -> Self {
        Self {
            podman,
            access: target.access_for(model),
            target,
            folder: Arc::new(folder),
            name: format!("acpc-hosted-{}", Uuid::new_v4()),
            behind: None,
            workspace: None,
            size_watch: None,
        }
    }

    pub(super) fn with_workspace(mut self, lease: &WorkspaceLease, room: &Room) -> Self {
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
            most_bytes: room.most_bytes,
            is_full: room.full.is_some(),
        });
        self
    }

    pub(super) fn watched(mut self, temporary_mb: u64) -> Self {
        let own = |folder| WatchedFolder {
            folder,
            most_bytes: temporary_mb * BYTES_PER_MB,
        };
        let workspace = match &self.workspace {
            Some(workspace) => (!workspace.is_full).then(|| WatchedFolder {
                folder: workspace.mount.clone(),
                most_bytes: workspace.most_bytes,
            }),
            None => Some(own(self.folder.workspace())),
        };
        let folders = std::iter::once(own(self.folder.home())).chain(workspace);
        let (podman, name) = (self.podman.clone(), self.name.clone());
        self.size_watch = Some(SizeWatch::start(folders.collect(), async move {
            podman.remove_exact(&name).await;
        }));
        self
    }

    pub(super) fn home_files(&self, paths: &[String]) -> BTreeMap<String, Vec<u8>> {
        self.folder.read_home_files(paths)
    }

    pub(super) fn pass(&self) -> anyhow::Result<AgentPass> {
        self.access.pass("access")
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
            process.args(["--entrypoint", &self.command(), &self.target.image]);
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
            .args(["--entrypoint", RELAY_IN_CONTAINER, &self.target.image])
            .args(["--agent-relay", DOOR_IN_CONTAINER, "--"])
            .arg(self.command());
    }

    fn command(&self) -> String {
        if self.target.installed.is_some() {
            format!("{HARNESS_IN_CONTAINER}/{}", self.target.command)
        } else {
            self.target.command.clone()
        }
    }

    fn apply_workspace_args(&self, process: &mut Command) {
        if let Some(workspace) = &self.workspace {
            process
                .arg(format!(
                    "--volume={}:/workspace:{},Z,nodev,nosuid,noexec",
                    workspace.mount.display(),
                    if workspace.is_full { "ro" } else { "rw" }
                ))
                .arg("--cidfile")
                .arg(&workspace.cidfile);
        } else {
            process.arg(format!(
                "--volume={}:/workspace:rw,Z,nodev,nosuid,noexec",
                self.folder.workspace().display()
            ));
        }
    }

    pub(super) fn prepared_launch(&self) -> PreparedLaunch {
        prepare_launch(
            &self.target.command,
            &self.target.args,
            &self.target.environment,
            LaunchPlace::Container,
        )
    }

    pub(super) fn launch(&self, prepared: &PreparedLaunch) -> Command {
        let mut process = self.podman.command();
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
        ]);
        process.arg(format!(
            "--volume={}:/tmp:rw,Z,nodev,nosuid,noexec",
            self.folder.home().display()
        ));
        self.apply_workspace_args(&mut process);
        if let Some(installed) = &self.target.installed {
            process.arg(format!(
                "--volume={}:{HARNESS_IN_CONTAINER}:ro,z",
                installed.folder.display()
            ));
        }
        process
            .arg(format!("--memory={}m", self.target.memory_mb))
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

    pub(super) fn cause_of_loss(&self) -> impl Future<Output = Option<String>> + Send + 'static {
        let commands = self.clone();
        let megabytes = self.target.memory_mb;
        let cause = async move {
            if let Some(reason) = commands.size_watch.as_ref().and_then(SizeWatch::reason) {
                return Some(reason);
            }
            commands.podman.answer(["wait", &commands.name]).await;
            let killed = commands
                .podman
                .answer([
                    "inspect",
                    "--format",
                    "{{.State.OOMKilled}}",
                    &commands.name,
                ])
                .await?;
            (killed.trim() == "true").then(|| t!(OUT_OF_MEMORY, megabytes = megabytes).into_owned())
        };
        async {
            tokio::time::timeout(TIME_FOR_CAUSE_OF_LOSS, cause)
                .await
                .ok()?
        }
    }

    pub(super) async fn remove(self) {
        if self.remove_by_cidfile().await {
            return;
        }
        self.podman.remove_exact(&self.name).await;
    }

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
        self.podman.remove_exact(id).await;
        true
    }
}
