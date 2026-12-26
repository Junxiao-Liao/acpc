use std::path::Path;

use acpc_core::transport::WireTransport;
use acpc_core::{NativeConnection, NewSession, Session, connect_process};
use rust_i18n::t;
#[cfg(feature = "cloud-catalog")]
use uuid::Uuid;

#[cfg(feature = "cloud-catalog")]
use crate::ApiError;
use crate::hosted_runtime::command::ContainerCommands;
#[cfg(feature = "cloud-catalog")]
use crate::hosted_runtime::config::Target;
use crate::hosted_runtime::config::{self, RuntimeConfig};
use crate::hosted_runtime::strings::{
    ACP_INITIALIZATION_FAILED, ACP_SESSION_FAILED, LAUNCH_FAILED,
};
#[cfg(feature = "cloud-catalog")]
use crate::hosted_runtime::workspace::WorkspaceLease;

#[derive(Clone)]
pub(crate) struct HostedRuntime(RuntimeConfig);

impl HostedRuntime {
    pub(crate) async fn open(path: &Path) -> anyhow::Result<Self> {
        let config = config::read(path).await?;
        let commands = ContainerCommands::new(config.clone());
        commands.require_rootless().await?;
        sweep_orphans(&commands, &config).await;
        Ok(Self(config))
    }

    pub(crate) async fn start(&self) -> anyhow::Result<Session> {
        Box::pin(start_container(
            ContainerCommands::new(self.0.legacy()),
            false,
        ))
        .await
    }

    pub(crate) async fn start_secret_chat(&self) -> anyhow::Result<Session> {
        Box::pin(start_container(
            ContainerCommands::new(self.0.legacy()),
            true,
        ))
        .await
    }

    #[cfg(feature = "cloud-catalog")]
    pub(crate) fn target(&self, name: Option<&str>) -> anyhow::Result<(&str, &Target)> {
        self.0.target(name)
    }

    #[cfg(feature = "cloud-catalog")]
    pub(crate) fn target_names(&self) -> Vec<String> {
        self.0.target_names()
    }

    #[cfg(feature = "cloud-catalog")]
    pub(crate) fn has_targets(&self) -> bool {
        self.0.has_targets()
    }

    #[cfg(feature = "cloud-catalog")]
    pub(crate) async fn start_target(
        &self,
        target: &Target,
        model: &str,
        lease: Option<&WorkspaceLease>,
        forms: bool,
    ) -> anyhow::Result<Session> {
        let commands = ContainerCommands::new(self.0.with_target(target));
        let commands = match lease {
            Some(lease) => commands.with_workspace(lease),
            None => commands,
        };
        let mut session = Box::pin(start_container(commands, forms)).await?;
        if let Err(error) = session.set_model(model).await {
            session.shutdown().await;
            return Err(error);
        }
        Ok(session)
    }

    #[cfg(feature = "cloud-catalog")]
    pub(crate) async fn sweep_workspace_orphans(&self, active: &std::collections::HashSet<Uuid>) {
        if let Some(root) = &self.0.workspace_root {
            super::workspace::sweep_orphans(root, active).await;
        }
    }

    #[cfg(feature = "cloud-catalog")]
    pub(crate) async fn acquire_workspace(
        &self,
        chat: Uuid,
    ) -> Result<Option<WorkspaceLease>, ApiError> {
        match &self.0.workspace_root {
            Some(root) => super::workspace::acquire(root.clone(), chat)
                .await
                .map(Some),
            None => Ok(None),
        }
    }
}

#[cfg(feature = "cloud-catalog")]
async fn sweep_orphans(commands: &ContainerCommands, config: &RuntimeConfig) {
    commands
        .sweep_orphans(config.workspace_root.as_deref())
        .await;
}

#[cfg(not(feature = "cloud-catalog"))]
async fn sweep_orphans(commands: &ContainerCommands, _: &RuntimeConfig) {
    commands.sweep_orphans(None).await;
}

fn container_transport(commands: ContainerCommands) -> anyhow::Result<WireTransport> {
    let launch = commands.prepared_launch();
    let mut transport = connect_process(commands.launch(&launch), commands.remove())
        .map_err(|error| error.context(t!(LAUNCH_FAILED).to_string()))?;
    transport.native_delegation = launch.native_delegation;
    Ok(transport)
}

async fn start_container(commands: ContainerCommands, forms: bool) -> anyhow::Result<Session> {
    let connection = Box::pin(NativeConnection::open(
        container_transport(commands)?,
        forms,
    ))
    .await
    .map_err(|error| error.context(t!(ACP_INITIALIZATION_FAILED).to_string()))?;
    connection
        .new_session(NewSession::in_directory("/workspace"))
        .await
        .map_err(|error| error.context(t!(ACP_SESSION_FAILED).to_string()))
}
