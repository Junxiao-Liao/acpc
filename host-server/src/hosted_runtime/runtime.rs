use std::path::Path;

use acpc_core::{NativeConnection, Peer, Session, connect_process};
use anyhow::anyhow;
#[cfg(feature = "cloud-catalog")]
use uuid::Uuid;

#[cfg(feature = "cloud-catalog")]
use crate::ApiError;
use crate::hosted_runtime::command::ContainerCommands;
use crate::hosted_runtime::config::{self, RuntimeConfig};
#[cfg(feature = "cloud-catalog")]
use crate::hosted_runtime::workspace::WorkspaceLease;

#[derive(Clone)]
pub(crate) struct HostedRuntime(RuntimeConfig);

impl HostedRuntime {
    pub(crate) async fn open(path: &Path) -> anyhow::Result<Self> {
        let config = config::read(path).await?;
        ContainerCommands::new(config.clone())
            .require_rootless()
            .await?;
        Ok(Self(config))
    }

    pub(crate) async fn start(&self) -> anyhow::Result<Session> {
        start_container(ContainerCommands::new(self.0.clone()), false).await
    }

    pub(crate) async fn start_secret_chat(&self) -> anyhow::Result<Session> {
        start_container(ContainerCommands::new(self.0.clone()), true).await
    }

    #[cfg(feature = "cloud-catalog")]
    pub(crate) async fn start_workspace(&self, lease: &WorkspaceLease) -> anyhow::Result<Session> {
        start_container(
            ContainerCommands::new(self.0.clone()).with_workspace(lease),
            false,
        )
        .await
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

async fn start_container(commands: ContainerCommands, forms: bool) -> anyhow::Result<Session> {
    let transport = connect_process(commands.launch(), commands.remove())
        .map_err(|_| anyhow!("hosted runtime launch failed"))?;
    let connection = NativeConnection::open_with_forms(Peer::new(transport), forms)
        .await
        .map_err(|_| anyhow!("hosted runtime ACP initialization failed"))?;
    connection
        .new_session("/workspace")
        .await
        .map_err(|_| anyhow!("hosted runtime ACP session failed"))
}
