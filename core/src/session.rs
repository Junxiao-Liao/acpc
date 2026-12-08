use std::time::Duration;

use acpc_protocol::approvals::PermissionDecision;
use acpc_protocol::negotiation::{Negotiated, Version};
use acpc_protocol::rpc::RpcMessage;
use anyhow::{anyhow, ensure};
use futures_util::stream::{FuturesUnordered, StreamExt};
use serde_json::{Value, json};
use tokio::sync::oneshot;
use tokio::time::timeout;
use uuid::Uuid;

use crate::approvals::DecisionBroker;
use crate::approvals::broker::ApprovalOpening;
use crate::peer::{Peer, reject_agent_request};

pub struct Session {
    peer: Peer,
    pub negotiated: Negotiated,
    pub native_id: String,
}

impl Session {
    pub(crate) fn new(peer: Peer, negotiated: Negotiated, native_id: String) -> Self {
        Self {
            peer,
            negotiated,
            native_id,
        }
    }

    pub async fn prompt(
        &mut self,
        text: &str,
        on_update: impl AsyncFnMut(Value) -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        self.prompt_with_decisions(text, None, on_update).await
    }

    pub async fn prompt_with_decisions(
        &mut self,
        text: &str,
        broker: Option<&DecisionBroker>,
        mut on_update: impl AsyncFnMut(Value) -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        ensure!(!text.is_empty(), "prompt must not be empty");
        let version = self.negotiated.version;
        let mut pending_replies = FuturesUnordered::new();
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
                let message = tokio::select! {
                    message = self.peer.receive() => message?,
                    reply = pending_replies.next(), if !pending_replies.is_empty() => {
                        if let Some(reply) = reply.transpose()?.flatten() {
                            self.peer.send(reply).await?;
                        }
                        continue;
                    }
                };
                match message {
                    RpcMessage::Response { id, outcome } if id == expected_id => {
                        outcome
                            .map_err(|error| anyhow!("agent returned error code {}", error.code))?;
                        if version == Version::V1 {
                            return Ok(());
                        }
                        acknowledged = true;
                    }
                    RpcMessage::Response { .. } => {}
                    RpcMessage::Request { id, method, params } => {
                        let in_scope = params.get("sessionId").and_then(Value::as_str)
                            == Some(self.native_id.as_str());
                        if let (Some(broker), true) =
                            (broker, method == "session/request_permission" && in_scope)
                        {
                            match broker
                                .open_request(id, &params, self.negotiated.version)
                                .await?
                            {
                                ApprovalOpening::Reply(reply) => self.peer.send(reply).await?,
                                ApprovalOpening::Pending {
                                    decision_id,
                                    response,
                                } => {
                                    pending_replies.push(wait_for_permission(
                                        broker,
                                        decision_id,
                                        response,
                                    ));
                                }
                                ApprovalOpening::Ignored => {}
                            }
                        } else {
                            reject_agent_request(&self.peer, id, &method).await?;
                        }
                    }
                    RpcMessage::Notification { method, params } => {
                        if method == "$/cancel_request" {
                            if let (Some(broker), Some(request_id)) =
                                (broker, params.get("requestId"))
                            {
                                broker.cancel_rpc_request(request_id).await?;
                            }
                            continue;
                        }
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
        let primary = match result {
            Ok(result) => result,
            Err(_) => Err(anyhow!("prompt timed out")),
        };
        let cancellation = match broker {
            Some(broker) => broker.cancel_pending().await,
            None => Ok(()),
        };
        let mut drain_error = None;
        if primary.is_ok() {
            let _ = timeout(Duration::from_secs(2), async {
                while let Some(reply) = pending_replies.next().await {
                    match reply {
                        Ok(Some(reply)) => {
                            let _ = self.peer.send(reply).await;
                        }
                        Ok(None) => {}
                        Err(error) => {
                            if drain_error.is_none() {
                                drain_error = Some(error);
                            }
                        }
                    }
                }
            })
            .await;
        }
        primary?;
        cancellation?;
        match drain_error {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }

    pub async fn shutdown(self) {
        self.peer.shutdown().await;
    }
}

async fn wait_for_permission(
    broker: &DecisionBroker,
    decision_id: Uuid,
    mut response: oneshot::Receiver<Value>,
) -> anyhow::Result<Option<Value>> {
    match timeout(Duration::from_secs(60), &mut response).await {
        Ok(value) => Ok(value.ok()),
        Err(_) => {
            broker
                .resolve(decision_id, PermissionDecision::Cancel)
                .await?;
            Ok(response.await.ok())
        }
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
