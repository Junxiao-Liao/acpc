use std::path::Path;
use std::time::Duration;

use acpc_protocol::negotiation::{self, Capabilities, Version};
use anyhow::{anyhow, bail};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::time::timeout;

use crate::peer::Peer;
use crate::registry::Harness;
use crate::transport::connect;

const PROBE_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HarnessProbeResult {
    pub protocol_version: Version,
    pub agent_name: Option<String>,
    pub agent_version: Option<String>,
    pub capabilities: Capabilities,
}

impl HarnessProbeResult {
    pub fn protocol_label(&self) -> &'static str {
        match self.protocol_version {
            Version::V1 => "v1",
            Version::V2 => "v2",
        }
    }

    pub fn summary(&self) -> String {
        let proto = self.protocol_label();
        let identity = match (self.agent_name.as_deref(), self.agent_version.as_deref()) {
            (Some(name), Some(ver)) => format!("{name} {ver}"),
            (Some(name), None) => name.to_owned(),
            (None, _) => "ACP agent".to_owned(),
        };
        let mut caps = Vec::new();
        if self.capabilities.resume {
            caps.push("resume");
        }
        if self.capabilities.load {
            caps.push("load");
        }
        if self.capabilities.system_prompt {
            caps.push("systemPrompt");
        }
        if self.capabilities.additional_directories {
            caps.push("addDirs");
        }
        if self.capabilities.subagents {
            caps.push("subagents");
        }
        if caps.is_empty() {
            format!("ACP {proto} · {identity}")
        } else {
            format!("ACP {proto} · {identity} ({})", caps.join(", "))
        }
    }
}

pub async fn probe_harness(
    harness: &Harness,
    local_cwd: &Path,
) -> anyhow::Result<HarnessProbeResult> {
    let transport = connect(harness, local_cwd).await?;
    let mut peer = Peer::new(transport);
    let response = match timeout(
        PROBE_TIMEOUT,
        peer.call("initialize", negotiation::initialize(true)),
    )
    .await
    {
        Ok(Ok(response)) => response,
        Ok(Err(error)) => {
            peer.shutdown().await;
            return Err(error);
        }
        Err(_) => {
            peer.shutdown().await;
            bail!("ACP initialize handshake timed out after 10s");
        }
    };
    peer.shutdown().await;

    let negotiated = negotiation::negotiate(&response).map_err(|error| anyhow!(error))?;
    if !negotiated.capabilities.sessions {
        bail!("agent responded to initialize but does not support sessions");
    }
    let info = response
        .get("info")
        .or_else(|| response.get("agentInfo"))
        .and_then(Value::as_object);
    let agent_name = info
        .and_then(|obj| obj.get("name"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    let agent_version = info
        .and_then(|obj| obj.get("version"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned);

    Ok(HarnessProbeResult {
        protocol_version: negotiated.version,
        agent_name,
        agent_version,
        capabilities: negotiated.capabilities,
    })
}
