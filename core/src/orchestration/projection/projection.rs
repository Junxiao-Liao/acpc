use acpc_protocol::session_path::absolute_wire_path;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::approvals::DecisionBroker;

use crate::orchestration::policy::OrchestrationTier;
use crate::orchestration::usage_rollup::UsageRollup;
use crate::orchestration::usage_update::UsagePatch;

#[derive(Clone)]
pub(crate) struct ProjectionSender {
    pub tx: tokio::sync::mpsc::Sender<ProjectionMessage>,
    pub broker: Option<DecisionBroker>,
    pub cancellation: CancellationToken,
}

pub(crate) enum ProjectionMessage {
    Update(OrchestrationUpdate),
    Usage {
        session_id: String,
        patch: UsagePatch,
    },
}

pub(crate) async fn publish(
    sink: &ProjectionSender,
    update: OrchestrationUpdate,
) -> anyhow::Result<()> {
    sink.tx
        .send(ProjectionMessage::Update(update))
        .await
        .map_err(|_| anyhow::anyhow!("orchestration projection closed"))
}

pub(crate) async fn publish_active(
    sink: &ProjectionSender,
    update: OrchestrationUpdate,
) -> anyhow::Result<()> {
    tokio::select! {
        biased;
        _ = sink.cancellation.cancelled() => Err(anyhow::anyhow!("orchestration turn cancelled")),
        result = sink.tx.send(ProjectionMessage::Update(update)) => {
            result.map_err(|_| anyhow::anyhow!("orchestration projection closed"))
        }
    }
}

pub(crate) async fn publish_usage(
    sink: &ProjectionSender,
    session_id: &str,
    patch: UsagePatch,
) -> anyhow::Result<()> {
    sink.tx
        .send(ProjectionMessage::Usage {
            session_id: session_id.to_owned(),
            patch,
        })
        .await
        .map_err(|_| anyhow::anyhow!("orchestration projection closed"))
}

pub(crate) fn expand_message(
    message: ProjectionMessage,
    usage: &mut UsageRollup,
) -> Vec<OrchestrationUpdate> {
    match message {
        ProjectionMessage::Usage { session_id, patch } => usage.apply(&session_id, patch),
        ProjectionMessage::Update(update) => {
            let mut changes = if update.update.get("sessionUpdate").and_then(Value::as_str)
                == Some("subagent_update")
            {
                update
                    .update
                    .get("sessionId")
                    .and_then(Value::as_str)
                    .map_or_else(Vec::new, |child_id| {
                        let worker = update
                            .update
                            .get("worker_name")
                            .and_then(Value::as_str)
                            .map(str::to_owned)
                            .or_else(|| {
                                update
                                    .update
                                    .get("title")
                                    .and_then(Value::as_str)
                                    .map(str::to_owned)
                            });
                        let tier = update
                            .update
                            .get("tier")
                            .and_then(Value::as_str)
                            .map(str::to_owned);
                        let spawn_seq = update
                            .update
                            .get("spawn_seq")
                            .and_then(Value::as_u64)
                            .unwrap_or(0);
                        usage.register_child(&update.session_id, child_id, worker, tier, spawn_seq)
                    })
            } else {
                Vec::new()
            };
            let terminal_child = update
                .update
                .get("sessionId")
                .and_then(Value::as_str)
                .filter(|_| {
                    update.update.get("sessionUpdate").and_then(Value::as_str)
                        == Some("subagent_update")
                        && update
                            .update
                            .get("state")
                            .and_then(|state| state.get("state"))
                            .and_then(Value::as_str)
                            == Some("idle")
                        && update
                            .update
                            .get("state")
                            .and_then(|state| state.get("stopReason"))
                            .and_then(Value::as_str)
                            .is_some()
                })
                .map(str::to_owned);
            let mut result = Vec::with_capacity(1 + changes.len());
            result.push(update);
            result.append(&mut changes);
            if let Some(child_id) = terminal_child {
                result.extend(usage.close_child(&child_id));
            }
            result
        }
    }
}

pub struct OrchestrationUpdate {
    pub session_id: String,
    pub update: Value,
}

#[derive(Clone)]
pub(crate) struct ProjectionMeta {
    pub parent_session_id: String,
    pub tier: OrchestrationTier,
    pub worker_name: Option<String>,
    pub spawn_seq: u64,
    pub harness_id: Option<String>,
    pub native_session_id: Option<String>,
    pub model_id: Option<String>,
    pub effort: Option<String>,
}

impl ProjectionMeta {
    pub fn root(session_id: &str) -> Self {
        Self {
            parent_session_id: session_id.to_owned(),
            tier: OrchestrationTier::Lead,
            worker_name: None,
            spawn_seq: 0,
            harness_id: None,
            native_session_id: None,
            model_id: None,
            effort: None,
        }
    }

    pub fn child(
        parent_session_id: &str,
        tier: OrchestrationTier,
        worker_name: &str,
        spawn_seq: u64,
    ) -> Self {
        Self {
            parent_session_id: parent_session_id.to_owned(),
            tier,
            worker_name: Some(worker_name.to_owned()),
            spawn_seq,
            harness_id: None,
            native_session_id: None,
            model_id: None,
            effort: None,
        }
    }

    pub fn with_execution(
        mut self,
        harness_id: &str,
        model_id: Option<&str>,
        effort: Option<&str>,
    ) -> Self {
        self.harness_id = Some(harness_id.to_owned());
        self.model_id = model_id.map(str::to_owned);
        self.effort = effort.map(str::to_owned);
        self
    }

    pub fn with_native_session(mut self, native_session_id: Option<&str>) -> Self {
        self.native_session_id = native_session_id.map(str::to_owned);
        self
    }
}

pub fn scoped(session_id: &str, update: Value) -> OrchestrationUpdate {
    OrchestrationUpdate {
        session_id: session_id.to_owned(),
        update,
    }
}

pub(crate) fn scoped_with_meta(
    session_id: &str,
    meta: &ProjectionMeta,
    mut update: Value,
) -> OrchestrationUpdate {
    update["parent_session_id"] = json!(meta.parent_session_id);
    update["tier"] = json!(meta.tier.as_str());
    if let Some(worker) = &meta.worker_name {
        update["worker_name"] = json!(worker);
    }
    if meta.spawn_seq != 0 {
        update["spawn_seq"] = json!(meta.spawn_seq);
    }
    if let Some(harness_id) = &meta.harness_id {
        update["harness_id"] = json!(harness_id);
    }
    if let Some(native_session_id) = &meta.native_session_id {
        update["native_session_id"] = json!(native_session_id);
    }
    if let Some(model_id) = &meta.model_id {
        update["model_id"] = json!(model_id);
    }
    if let Some(effort) = &meta.effort {
        update["effort"] = json!(effort);
    }
    scoped(session_id, update)
}

pub fn subagent(
    projection_id: &str,
    title: &str,
    cwd: &str,
    state: &str,
    stop_reason: Option<&str>,
    elapsed_ms: Option<u64>,
) -> Value {
    let mut snapshot = json!({"state":state});
    if let Some(stop_reason) = stop_reason {
        snapshot["stopReason"] = json!(stop_reason);
    }
    let mut update = json!({
        "sessionUpdate":"subagent_update",
        "sessionId":projection_id,
        "title":title,
        "description":"ACP delegated worker",
        "state":snapshot,
    });
    if let Some(elapsed_ms) = elapsed_ms {
        update["elapsed_ms"] = json!(elapsed_ms);
    }
    if absolute_wire_path(cwd) {
        update["cwd"] = json!(cwd);
    }
    update
}

pub fn session_message(sender: &str, recipient: &str, text: &str) -> Value {
    json!({
        "sessionUpdate":"session_message",
        "messageId":Uuid::new_v4().to_string(),
        "senderSessionId":sender,
        "recipientSessionId":recipient,
        "content":[{"type":"text","text":text}],
    })
}
