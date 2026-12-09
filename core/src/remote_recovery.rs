use std::time::Duration;

use acpc_protocol::negotiation::{Negotiated, Version};
use anyhow::{anyhow, ensure};
use tokio::time::{sleep, timeout};

use crate::native_connection::NativeConnection;
use crate::peer::Peer;
use crate::remote_connection::RemoteConnection;
use crate::session::Session;

pub(crate) async fn recover_remote(
    remote: Option<&RemoteConnection>,
    negotiated: &Negotiated,
    wire_cwd: &str,
    native_id: &str,
    forms: bool,
) -> anyhow::Result<Session> {
    let remote = remote.ok_or_else(|| anyhow!("session is not remote"))?;
    let capabilities = negotiated.capabilities;
    ensure!(
        match negotiated.version {
            Version::V1 => capabilities.load || capabilities.resume,
            Version::V2 => capabilities.resume,
        },
        "agent cannot attach to native sessions"
    );
    for delay in [0, 250, 500] {
        if delay != 0 {
            sleep(Duration::from_millis(delay)).await;
        }
        let result = timeout(Duration::from_secs(5), async {
            NativeConnection::open_with_forms(Peer::new(remote.connect().await?), forms)
                .await?
                .resume_session(wire_cwd, native_id)
                .await
        })
        .await;
        if let Ok(Ok(session)) = result {
            return Ok(session);
        }
    }
    Err(anyhow!("remote harness reattachment failed"))
}
