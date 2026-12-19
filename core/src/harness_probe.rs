use std::path::Path;
use std::time::Duration;

use acpc_protocol::capabilities::{SessionConfigChoice, SessionControls, SessionModel};
use acpc_protocol::negotiation::{self, Capabilities, Version};
use anyhow::{anyhow, bail};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::time::timeout;

use crate::peer::Peer;
use crate::registry::Harness;
use crate::transport::connect;

const PROBE_TIMEOUT: Duration = Duration::from_secs(12);
const SESSION_PROBE_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HarnessProbeResult {
    pub protocol_version: Version,
    pub agent_name: Option<String>,
    pub agent_version: Option<String>,
    pub capabilities: Capabilities,
    #[serde(default)]
    pub models: Vec<SessionModel>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_model: Option<String>,
    #[serde(default)]
    pub effort_options: Vec<SessionConfigChoice>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_effort: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_note: Option<String>,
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
        let mut parts = vec![format!("ACP {proto} · {identity}")];
        if !caps.is_empty() {
            parts.push(format!("({})", caps.join(", ")));
        }
        if !self.models.is_empty() {
            parts.push(format!("{} model(s)", self.models.len()));
        } else if let Some(note) = &self.session_note {
            parts.push(note.clone());
        }
        parts.join(" · ")
    }
}

pub async fn probe_harness_auto(
    harness: &Harness,
    local_cwd: &Path,
) -> anyhow::Result<(Harness, HarnessProbeResult)> {
    if !harness.args.is_empty() {
        let result = probe_harness(harness, local_cwd).await?;
        return Ok((harness.clone(), result));
    }
    let mut with_acp = harness.clone();
    with_acp.args = vec!["acp".to_owned()];
    match probe_harness(&with_acp, local_cwd).await {
        Ok(result) => Ok((with_acp, result)),
        Err(acp_err) => match probe_harness(harness, local_cwd).await {
            Ok(result) => Ok((harness.clone(), result)),
            Err(bare_err) => Err(anyhow!(
                "'{} acp' failed ({acp_err}); '{}' failed ({bare_err})",
                harness.command,
                harness.command
            )),
        },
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
            bail!("ACP initialize handshake timed out after 12s");
        }
    };

    let negotiated = match negotiation::negotiate(&response) {
        Ok(negotiated) => negotiated,
        Err(error) => {
            peer.shutdown().await;
            return Err(anyhow!(error));
        }
    };
    if !negotiated.capabilities.sessions {
        peer.shutdown().await;
        bail!("agent responded to initialize but does not support sessions");
    }

    let (controls, session_note) =
        probe_session_controls(&mut peer, harness, local_cwd, negotiated.version).await;
    peer.shutdown().await;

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

    let effort_options = controls
        .thought_level_option()
        .and_then(|option| option.select_options().map(<[SessionConfigChoice]>::to_vec))
        .unwrap_or_default();
    let current_effort = controls
        .thought_level_option()
        .and_then(|option| option.current_value_str().map(str::to_owned));
    Ok(HarnessProbeResult {
        protocol_version: negotiated.version,
        agent_name,
        agent_version,
        capabilities: negotiated.capabilities,
        models: controls.models,
        current_model: controls.current_model,
        effort_options,
        current_effort,
        session_note,
    })
}

async fn probe_session_controls(
    peer: &mut Peer,
    harness: &Harness,
    local_cwd: &Path,
    version: Version,
) -> (SessionControls, Option<String>) {
    let Ok(wire_cwd) = harness.wire_cwd(local_cwd) else {
        return (SessionControls::default(), None);
    };
    let mut controls = SessionControls::default();
    let params = if version == Version::V1 {
        json!({"cwd": wire_cwd, "mcpServers": []})
    } else {
        json!({"cwd": wire_cwd})
    };
    let session_reply = timeout(
        SESSION_PROBE_TIMEOUT,
        peer.call_with_updates("session/new", params, |method, params| {
            if method == "session/update"
                && let Some(update) = params.get("update").filter(|v| v.is_object())
            {
                controls.apply_session_update(update);
            }
            Ok(())
        }),
    )
    .await;
    match session_reply {
        Ok(Ok(response)) => {
            controls.apply_session_response(&response);
            if version == Version::V2
                && let Some(session_id) = response.get("sessionId").and_then(Value::as_str)
            {
                let _ = timeout(
                    Duration::from_secs(2),
                    peer.call("session/close", json!({"sessionId": session_id})),
                )
                .await;
            }
            (controls, None)
        }
        Ok(Err(error)) => (
            SessionControls::default(),
            Some(format!("models unavailable ({error})")),
        ),
        Err(_) => (
            SessionControls::default(),
            Some("model discovery timed out".to_owned()),
        ),
    }
}
