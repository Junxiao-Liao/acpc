use std::ffi::OsString;
use std::path::Path;
use std::time::Duration;

use acpc_protocol::capabilities::{SessionConfigChoice, SessionControls, SessionModel};
use acpc_protocol::negotiation::{self, Capabilities, Version};
use acpc_protocol::rpc::RpcMessage;
use anyhow::{anyhow, bail};
use rust_i18n::t;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::time::timeout;

use crate::driver_error::{DriverError, classify_driver_error};
use crate::native_delegation::start_harness;
use crate::peer::{Peer, Received, reject_agent_request};
use crate::registry::Harness;
use crate::strings::harness_probe::{
    AUTO_PROBE_FAILED, MODEL_EFFORT_PROBE_FAILED, MODELS_UNAVAILABLE, SESSIONS_UNSUPPORTED,
    SUMMARY_ACP_AGENT, SUMMARY_CAPABILITIES, SUMMARY_MODEL_COUNT, SUMMARY_ONE_MODEL,
    SUMMARY_PROTOCOL,
};

const AUTHENTICATION_REQUIRED: &str = "-32000";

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
    #[serde(default)]
    pub sign_in_required: bool,
}

struct SessionProbe {
    controls: SessionControls,
    note: Option<String>,
    sign_in_required: bool,
}

impl SessionProbe {
    fn without_controls(note: Option<String>) -> Self {
        Self {
            controls: SessionControls::default(),
            note,
            sign_in_required: false,
        }
    }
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
            (None, _) => t!(SUMMARY_ACP_AGENT).to_string(),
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
        let mut parts = vec![t!(SUMMARY_PROTOCOL, proto = proto, identity = identity).to_string()];
        if !caps.is_empty() {
            parts.push(t!(SUMMARY_CAPABILITIES, capabilities = caps.join(", ")).to_string());
        }
        match (self.models.len(), &self.session_note) {
            (0, Some(note)) => parts.push(note.clone()),
            (0, None) => {}
            (1, _) => parts.push(t!(SUMMARY_ONE_MODEL).to_string()),
            (count, _) => parts.push(t!(SUMMARY_MODEL_COUNT, count = count).to_string()),
        }
        parts.join(" · ")
    }
}

pub fn finds_program(harness: &Harness, local_cwd: &Path) -> bool {
    let search_path = harness
        .env
        .get("PATH")
        .map(OsString::from)
        .or_else(|| std::env::var_os("PATH"));
    which::which_in(&harness.command, search_path, local_cwd).is_ok()
}

pub async fn probe_harness_auto(
    harness: &Harness,
    local_cwd: &Path,
) -> anyhow::Result<(Harness, HarnessProbeResult)> {
    probe_harness_auto_for_model(harness, local_cwd, None).await
}

pub async fn probe_harness_auto_for_model(
    harness: &Harness,
    local_cwd: &Path,
    model_id: Option<&str>,
) -> anyhow::Result<(Harness, HarnessProbeResult)> {
    if !harness.args.is_empty() {
        let result = probe_harness_for_model(harness, local_cwd, model_id).await?;
        return Ok((harness.clone(), result));
    }
    let mut with_acp = harness.clone();
    with_acp.args = vec!["acp".to_owned()];
    match probe_harness_for_model(&with_acp, local_cwd, model_id).await {
        Ok(result) => Ok((with_acp, result)),
        Err(silent)
            if matches!(
                classify_driver_error(&silent),
                Some(DriverError::TurnTimeout(_))
            ) =>
        {
            Err(silent)
        }
        Err(acp_err) => match probe_harness_for_model(harness, local_cwd, model_id).await {
            Ok(result) => Ok((harness.clone(), result)),
            Err(bare_err) => Err(anyhow!(
                t!(
                    AUTO_PROBE_FAILED,
                    acp_command = harness.command,
                    acp_error = acp_err,
                    bare_command = harness.command,
                    bare_error = bare_err
                )
                .to_string()
            )),
        },
    }
}

pub async fn probe_harness(
    harness: &Harness,
    local_cwd: &Path,
) -> anyhow::Result<HarnessProbeResult> {
    probe_harness_for_model(harness, local_cwd, None).await
}

pub async fn probe_harness_for_model(
    harness: &Harness,
    local_cwd: &Path,
    model_id: Option<&str>,
) -> anyhow::Result<HarnessProbeResult> {
    let (mut peer, response) = start_harness(harness, local_cwd, true).await?;

    let negotiated = match negotiation::negotiate(&response) {
        Ok(negotiated) => negotiated,
        Err(error) => {
            peer.shutdown().await;
            return Err(anyhow!(error));
        }
    };
    if !negotiated.capabilities.sessions {
        peer.shutdown().await;
        bail!(t!(SESSIONS_UNSUPPORTED).to_string());
    }

    let SessionProbe {
        controls,
        note: session_note,
        sign_in_required,
    } = probe_session_controls(&mut peer, harness, local_cwd, negotiated.version, model_id).await;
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
        sign_in_required,
    })
}

async fn set_probe_model(
    peer: &mut Peer,
    controls: &mut SessionControls,
    session_id: &str,
    version: Version,
    model_id: &str,
) -> anyhow::Result<()> {
    let prefer_config = controls.model_config_id.is_some()
        || (controls.models.is_empty() && version == Version::V2);
    if prefer_config {
        let config_id = controls
            .model_config_id
            .clone()
            .unwrap_or_else(|| "model".to_owned());
        let params = if version == Version::V2 {
            json!({
                "sessionId": session_id,
                "configId": config_id,
                "type": "id",
                "value": model_id,
            })
        } else {
            json!({
                "sessionId": session_id,
                "configId": config_id,
                "value": model_id,
            })
        };
        match call_probe_control_updates(
            peer,
            controls,
            "session/set_config_option",
            params,
            session_id,
        )
        .await
        {
            Ok(response) => {
                controls.apply_session_response(&response);
                controls.current_model = Some(model_id.to_owned());
                return Ok(());
            }
            Err(error) if error.to_string().contains("-32601") => {}
            Err(error) => return Err(error),
        }
    }
    match call_probe_control_updates(
        peer,
        controls,
        "session/set_model",
        json!({"sessionId": session_id, "modelId": model_id}),
        session_id,
    )
    .await
    {
        Ok(_) => {
            controls.current_model = Some(model_id.to_owned());
            Ok(())
        }
        Err(error) if error.to_string().contains("-32601") => {
            let params = if version == Version::V2 {
                json!({
                    "sessionId": session_id,
                    "configId": "model",
                    "type": "id",
                    "value": model_id,
                })
            } else {
                json!({
                    "sessionId": session_id,
                    "configId": "model",
                    "value": model_id,
                })
            };
            let response = call_probe_control_updates(
                peer,
                controls,
                "session/set_config_option",
                params,
                session_id,
            )
            .await?;
            controls.apply_session_response(&response);
            controls.current_model = Some(model_id.to_owned());
            Ok(())
        }
        Err(error) => Err(error),
    }
}

async fn call_probe_control_updates(
    peer: &mut Peer,
    controls: &mut SessionControls,
    method: &str,
    params: Value,
    session_id: &str,
) -> anyhow::Result<Value> {
    let mut control_updates = Vec::new();
    let response = peer
        .call_with_updates(method, params, |update_method, update_params| {
            if update_method != "session/update"
                || update_params.get("sessionId").and_then(Value::as_str) != Some(session_id)
            {
                return Ok(());
            }
            let Some(update) = update_params
                .get("update")
                .filter(|value| value.is_object())
            else {
                return Ok(());
            };
            if matches!(
                update.get("sessionUpdate").and_then(Value::as_str),
                Some(
                    "available_commands_update"
                        | "current_model_update"
                        | "current_mode_update"
                        | "config_option_update"
                )
            ) {
                control_updates.push(update.clone());
            }
            Ok(())
        })
        .await?;
    for update in &control_updates {
        controls.apply_session_update(update);
    }
    Ok(response)
}

async fn drain_probe_updates(
    peer: &mut Peer,
    controls: &mut SessionControls,
    session_id: Option<&str>,
) {
    let deadline = tokio::time::Instant::now() + Duration::from_millis(1800);
    loop {
        if controls.models.is_empty() || controls.thought_level_option().is_none() {
        } else {
            return;
        }
        let now = tokio::time::Instant::now();
        if now >= deadline {
            return;
        }
        let Ok(Ok(received)) = timeout(deadline - now, peer.receive()).await else {
            return;
        };
        let Received::Rpc(message) = received else {
            continue;
        };
        match message {
            RpcMessage::Notification { method, params } if method == "session/update" => {
                if let Some(expected) = session_id
                    && params.get("sessionId").and_then(Value::as_str) != Some(expected)
                {
                    continue;
                }
                let Some(update) = params.get("update").filter(|value| value.is_object()) else {
                    continue;
                };
                let config_update = update.get("sessionUpdate").and_then(Value::as_str)
                    == Some("config_option_update");
                controls.apply_session_update(update);
                if config_update {
                    return;
                }
            }
            RpcMessage::Request { id, method, .. } => {
                let _ = reject_agent_request(peer, id, &method).await;
            }
            _ => {}
        }
    }
}

async fn probe_session_controls(
    peer: &mut Peer,
    harness: &Harness,
    local_cwd: &Path,
    version: Version,
    model_id: Option<&str>,
) -> SessionProbe {
    let Ok(wire_cwd) = harness.wire_cwd(local_cwd) else {
        return SessionProbe::without_controls(None);
    };
    let mut controls = SessionControls::default();
    let params = if version == Version::V1 {
        json!({"cwd": wire_cwd, "mcpServers": []})
    } else {
        json!({"cwd": wire_cwd})
    };
    let session_reply = peer
        .call_with_updates("session/new", params, |method, params| {
            if method == "session/update"
                && let Some(update) = params.get("update").filter(|v| v.is_object())
            {
                controls.apply_session_update(update);
            }
            Ok(())
        })
        .await;
    match session_reply {
        Ok(response) => {
            controls.apply_session_response(&response);
            let session_id = response.get("sessionId").and_then(Value::as_str);
            if controls.models.is_empty() || controls.thought_level_option().is_none() {
                drain_probe_updates(peer, &mut controls, session_id).await;
            }
            let mut probe_note = None;
            if let (Some(session_id), Some(target)) = (
                session_id,
                model_id.map(str::trim).filter(|value| !value.is_empty()),
            ) && controls.current_model.as_deref() != Some(target)
            {
                if let Err(error) =
                    set_probe_model(peer, &mut controls, session_id, version, target).await
                {
                    probe_note = Some(t!(MODEL_EFFORT_PROBE_FAILED, error = error).to_string());
                } else if controls.thought_level_option().is_none() {
                    drain_probe_updates(peer, &mut controls, Some(session_id)).await;
                }
            }
            if version == Version::V2
                && let Some(session_id) = session_id
            {
                let _ = timeout(
                    Duration::from_secs(2),
                    peer.call("session/close", json!({"sessionId": session_id})),
                )
                .await;
            }
            SessionProbe {
                controls,
                note: probe_note,
                sign_in_required: false,
            }
        }
        Err(error) => SessionProbe {
            sign_in_required: error.to_string().contains(AUTHENTICATION_REQUIRED),
            ..SessionProbe::without_controls(Some(
                t!(MODELS_UNAVAILABLE, error = error).to_string(),
            ))
        },
    }
}
