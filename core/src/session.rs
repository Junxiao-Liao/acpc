use std::time::Duration;

use acpc_protocol::negotiation::{self, Negotiated, Version};
use acpc_protocol::rpc::RpcMessage;
use acpc_protocol::session_path::absolute_wire_path;
use anyhow::{Context, anyhow, ensure};
use serde_json::{Value, json};
use tokio::time::timeout;

use crate::peer::{Peer, reject_agent_request};

pub struct Session {
    peer: Peer,
    pub negotiated: Negotiated,
    pub native_id: String,
}

impl Session {
    pub async fn open(mut peer: Peer, wire_cwd: &str) -> anyhow::Result<Self> {
        ensure!(
            absolute_wire_path(wire_cwd),
            "session cwd must be an absolute wire path"
        );
        let initialize_response = peer.call("initialize", negotiation::initialize()).await?;
        let negotiated =
            negotiation::negotiate(&initialize_response).map_err(anyhow::Error::msg)?;
        ensure!(
            negotiated.capabilities.sessions,
            "agent does not support sessions"
        );
        let created = peer
            .call("session/new", json!({"cwd":wire_cwd,"mcpServers":[]}))
            .await?;
        let native_id = created
            .get("sessionId")
            .and_then(Value::as_str)
            .filter(|session_id| !session_id.is_empty())
            .context("session/new did not return a nonempty sessionId")?
            .to_owned();
        Ok(Self {
            peer,
            negotiated,
            native_id,
        })
    }

    pub async fn prompt(
        &mut self,
        text: &str,
        mut on_update: impl AsyncFnMut(Value) -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        ensure!(!text.is_empty(), "prompt must not be empty");
        let version = self.negotiated.version;
        let result = timeout(Duration::from_secs(600), async {
            let request_id = self
                .peer
                .start_request(
                    "session/prompt",
                    json!({"sessionId":self.native_id,"prompt":[{"type":"text","text":text}]}),
                )
                .await?;
            let expected_id = Value::from(request_id);
            let mut acknowledged = false;
            let mut idle = false;
            let mut prompt_evidence = false;
            loop {
                if version == Version::V2 && acknowledged && idle {
                    return Ok(());
                }
                match self.peer.receive().await? {
                    RpcMessage::Response { id, outcome } if id == expected_id => {
                        outcome
                            .map_err(|error| anyhow!("agent returned error code {}", error.code))?;
                        if version == Version::V1 {
                            return Ok(());
                        }
                        acknowledged = true;
                    }
                    RpcMessage::Response { .. } => {}
                    RpcMessage::Request { id, method, .. } => {
                        reject_agent_request(&self.peer, id, &method).await?;
                    }
                    RpcMessage::Notification { method, params } => {
                        if method != "session/update" {
                            continue;
                        }
                        if params.get("sessionId").and_then(Value::as_str)
                            != Some(self.native_id.as_str())
                        {
                            continue;
                        }
                        let Some(update) = params.get("update").filter(|value| value.is_object())
                        else {
                            continue;
                        };
                        on_update(update.clone()).await?;
                        if version != Version::V2 {
                            continue;
                        }
                        let kind = update
                            .get("sessionUpdate")
                            .and_then(Value::as_str)
                            .unwrap_or("");
                        if kind == "state_update" {
                            match update.get("state").and_then(Value::as_str) {
                                Some("running" | "requires_action") => {
                                    prompt_evidence = true;
                                }
                                Some("idle") => {
                                    let has_stop_reason = update
                                        .get("stopReason")
                                        .is_some_and(|value| !value.is_null());
                                    if prompt_evidence || has_stop_reason {
                                        idle = true;
                                    }
                                }
                                _ => {}
                            }
                        } else if is_prompt_evidence(kind) {
                            prompt_evidence = true;
                        }
                    }
                }
            }
        })
        .await;
        match result {
            Ok(result) => result,
            Err(_) => Err(anyhow!("prompt timed out")),
        }
    }
    pub async fn shutdown(self) {
        self.peer.shutdown().await;
    }
}

fn is_prompt_evidence(kind: &str) -> bool {
    matches!(
        kind,
        "user_message"
            | "user_message_chunk"
            | "agent_message"
            | "agent_message_chunk"
            | "agent_thought"
            | "agent_thought_chunk"
            | "tool_call"
            | "tool_call_update"
            | "tool_call_content_chunk"
            | "terminal_update"
            | "terminal_output_chunk"
            | "plan_update"
            | "plan_removed"
    )
}
