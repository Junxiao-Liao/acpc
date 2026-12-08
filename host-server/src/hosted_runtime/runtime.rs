use std::path::Path;

use acpc_core::{NativeConnection, Peer, Session, connect_process};
use anyhow::anyhow;

use crate::hosted_runtime::command::ContainerCommands;
use crate::hosted_runtime::config::{self, RuntimeConfig};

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
        let commands = ContainerCommands::new(self.0.clone());
        let transport = connect_process(commands.launch(), commands.remove())
            .map_err(|_| anyhow!("hosted runtime launch failed"))?;
        let connection = NativeConnection::open(Peer::new(transport))
            .await
            .map_err(|_| anyhow!("hosted runtime ACP initialization failed"))?;
        connection
            .new_session("/workspace")
            .await
            .map_err(|_| anyhow!("hosted runtime ACP session failed"))
    }
}
