use std::path::Path;

use serde_json::Value;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

use crate::registry::Harness;
use crate::registry_binary::verify_executable;
use crate::remote_connection::RemoteConnection;
use crate::stdio::connect_stdio;

pub(crate) const CHANNEL_CAPACITY: usize = 64;
pub(crate) const MAX_FRAME_BYTES: usize = 8 * 1024 * 1024;

pub struct WireTransport {
    pub outgoing: mpsc::Sender<Value>,
    pub incoming: mpsc::Receiver<anyhow::Result<Value>>,
    pub(crate) shutdown: JoinHandle<()>,
    pub(crate) remote: Option<RemoteConnection>,
}

pub async fn connect(harness: &Harness, local_cwd: &Path) -> anyhow::Result<WireTransport> {
    match harness {
        Harness::Stdio {
            command,
            args,
            env,
            binary_sha256,
            ..
        } => {
            if let Some(pin) = binary_sha256 {
                verify_executable(command, pin).await?;
            }
            connect_stdio(command, args, env, local_cwd)
        }
        Harness::Remote {
            endpoint,
            bearer_token,
            ..
        } => {
            RemoteConnection::new(endpoint, bearer_token.as_deref())?
                .connect()
                .await
        }
    }
}
