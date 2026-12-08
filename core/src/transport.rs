use std::path::Path;

use anyhow::anyhow;
use serde_json::Value;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

use crate::registry::Harness;
use crate::registry_binary::verify_executable;
use crate::remote_endpoint::validate_endpoint;
use crate::remote_http::connect_http;
use crate::remote_websocket::connect_websocket;
use crate::stdio::connect_stdio;

pub(crate) const CHANNEL_CAPACITY: usize = 64;
pub(crate) const MAX_FRAME_BYTES: usize = 8 * 1024 * 1024;

pub struct WireTransport {
    pub outgoing: mpsc::Sender<Value>,
    pub incoming: mpsc::Receiver<anyhow::Result<Value>>,
    pub(crate) shutdown: JoinHandle<()>,
}

pub async fn connect(harness: &Harness, local_cwd: &Path) -> anyhow::Result<WireTransport> {
    match harness {
        Harness::Stdio {
            command,
            args,
            env,
            binary_sha256,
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
            let endpoint = validate_endpoint(endpoint)?;
            match endpoint.scheme() {
                "http" | "https" => connect_http(endpoint, bearer_token.as_deref()),
                "ws" | "wss" => connect_websocket(endpoint, bearer_token.as_deref()).await,
                _ => Err(anyhow!("unsupported ACP endpoint scheme")),
            }
        }
    }
}
