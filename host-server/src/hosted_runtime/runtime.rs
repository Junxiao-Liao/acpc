use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use acpc_core::transport::WireTransport;
use acpc_core::{NativeConnection, NewSession, Session, connect_process};
use anyhow::Context;
use rust_i18n::t;
#[cfg(feature = "cloud-catalog")]
use uuid::Uuid;

#[cfg(feature = "cloud-catalog")]
use crate::ApiError;
use crate::agent_gateway::Gateway;
use crate::hosted_runtime::agent_places::{AgentPlaces, memory_for_agents_mb};
use crate::hosted_runtime::command::ContainerCommands;
#[cfg(feature = "cloud-catalog")]
use crate::hosted_runtime::config::Target;
use crate::hosted_runtime::config::{self, RuntimeConfig};
use crate::hosted_runtime::strings::{
    ACP_INITIALIZATION_FAILED, ACP_SESSION_FAILED, LAUNCH_FAILED,
};
#[cfg(feature = "cloud-catalog")]
use crate::hosted_runtime::workspace::WorkspaceLease;

const TIME_BETWEEN_ORPHAN_CHECKS: Duration = Duration::from_secs(10 * 60);

#[derive(Clone)]
pub(crate) struct HostedRuntime {
    config: RuntimeConfig,
    gateway: Arc<Gateway>,
    places: AgentPlaces,
}

impl HostedRuntime {
    async fn start_container(
        &self,
        commands: ContainerCommands,
        forms: bool,
    ) -> anyhow::Result<Session> {
        let pass = commands.pass()?;
        let door = self.gateway.open_door(pass.rules)?;
        let commands = commands.behind(door, pass.variables)?;
        let connection = Box::pin(NativeConnection::open(
            container_transport(commands)?,
            forms,
        ))
        .await
        .with_context(|| t!(ACP_INITIALIZATION_FAILED).into_owned())?;
        connection
            .new_session(NewSession::in_directory("/workspace"))
            .await
            .with_context(|| t!(ACP_SESSION_FAILED).into_owned())
    }

    pub(crate) async fn open(path: &Path) -> anyhow::Result<Self> {
        let config = config::read(path).await?;
        let commands = ContainerCommands::new(config.clone());
        commands.require_rootless().await?;
        commands.remove_orphans().await;
        remove_leftover_cidfiles(&config).await;
        tokio::spawn(remove_orphans_regularly(commands));
        let memory_mb = config.agents_memory_mb.unwrap_or_else(memory_for_agents_mb);
        Ok(Self {
            places: AgentPlaces::new(memory_mb),
            config,
            gateway: Arc::new(Gateway::new()?),
        })
    }

    pub(crate) fn places(&self) -> &AgentPlaces {
        &self.places
    }

    pub(crate) fn secret_chat_memory_mb(&self) -> u64 {
        self.config.memory_mb
    }

    pub(crate) async fn start(&self) -> anyhow::Result<Session> {
        Box::pin(self.start_container(ContainerCommands::new(self.config.legacy()), false)).await
    }

    pub(crate) async fn start_secret_chat(&self) -> anyhow::Result<Session> {
        Box::pin(self.start_container(ContainerCommands::new(self.config.legacy()), true)).await
    }

    #[cfg(feature = "cloud-catalog")]
    pub(crate) fn target(&self, name: Option<&str>) -> anyhow::Result<(&str, &Target)> {
        self.config.target(name)
    }

    #[cfg(feature = "cloud-catalog")]
    pub(crate) fn target_names(&self) -> Vec<String> {
        self.config.target_names()
    }

    #[cfg(feature = "cloud-catalog")]
    pub(crate) fn has_targets(&self) -> bool {
        self.config.has_targets()
    }

    #[cfg(feature = "cloud-catalog")]
    pub(crate) async fn start_target(
        &self,
        target: &Target,
        model: &str,
        lease: Option<&WorkspaceLease>,
        forms: bool,
    ) -> anyhow::Result<Session> {
        let commands = ContainerCommands::new(self.config.with_target(target));
        let commands = match lease {
            Some(lease) => commands.with_workspace(lease),
            None => commands,
        };
        let mut session = Box::pin(self.start_container(commands, forms)).await?;
        if let Err(error) = session.set_model(model).await {
            session.shutdown().await;
            return Err(error);
        }
        Ok(session)
    }

    #[cfg(feature = "cloud-catalog")]
    pub(crate) async fn sweep_workspace_orphans(&self, active: &std::collections::HashSet<Uuid>) {
        if let Some(root) = &self.config.workspace_root {
            super::workspace::sweep_orphans(root, active).await;
        }
    }

    #[cfg(feature = "cloud-catalog")]
    pub(crate) async fn acquire_workspace(
        &self,
        chat: Uuid,
    ) -> Result<Option<WorkspaceLease>, ApiError> {
        match &self.config.workspace_root {
            Some(root) => super::workspace::acquire(root.clone(), chat)
                .await
                .map(Some),
            None => Ok(None),
        }
    }
}

async fn remove_orphans_regularly(commands: ContainerCommands) {
    loop {
        tokio::time::sleep(TIME_BETWEEN_ORPHAN_CHECKS).await;
        commands.remove_orphans().await;
    }
}

#[cfg(feature = "cloud-catalog")]
async fn remove_leftover_cidfiles(config: &RuntimeConfig) {
    if let Some(root) = &config.workspace_root {
        super::command::remove_cidfiles(root).await;
    }
}

#[cfg(not(feature = "cloud-catalog"))]
async fn remove_leftover_cidfiles(_: &RuntimeConfig) {}

fn container_transport(commands: ContainerCommands) -> anyhow::Result<WireTransport> {
    let launch = commands.prepared_launch();
    let mut transport = connect_process(
        commands.launch(&launch),
        commands.cause_of_loss(),
        commands.remove(),
    )
    .with_context(|| t!(LAUNCH_FAILED).into_owned())?;
    transport.native_delegation = launch.native_delegation;
    Ok(transport)
}
