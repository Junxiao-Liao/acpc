use std::path::Path;

use acpc_core::{NativeConnection, Peer, connect_process};
use anyhow::anyhow;

use crate::hosted_runtime::command::ContainerCommands;
use crate::hosted_runtime::config;

pub async fn check(path: &Path) -> anyhow::Result<()> {
    let commands = ContainerCommands::new(config::read(path).await?);
    commands.require_rootless().await?;
    let command = commands.launch();
    let transport = connect_process(command, commands.remove())
        .map_err(|_| anyhow!("hosted runtime launch failed"))?;
    let connection = NativeConnection::open(Peer::new(transport))
        .await
        .map_err(|_| anyhow!("hosted runtime ACP initialization failed"))?;
    let session = connection
        .new_session("/workspace")
        .await
        .map_err(|_| anyhow!("hosted runtime ACP session failed"))?;
    session.shutdown().await;
    Ok(())
}
