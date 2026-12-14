use acpc_protocol::session_path::absolute_wire_path;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::approvals::DecisionBroker;

use crate::orchestration::usage_rollup::UsageRollup;
use crate::orchestration::usage_update::UsagePatch;

#[derive(Clone)]
pub(super) struct ProjectionSender {
    pub tx: tokio::sync::mpsc::Sender<ProjectionMessage>,
    pub broker: Option<DecisionBroker>,
    pub cancellation: CancellationToken,
}

pub(super) enum ProjectionMessage {
    Update(OrchestrationUpdate),
    Usage {
        session_id: String,
        patch: UsagePatch,
    },
}

pub(super) async fn publish(
    sink: &ProjectionSender,
    update: OrchestrationUpdate,
) -> anyhow::Result<()> {
    sink.tx
        .send(ProjectionMessage::Update(update))
        .await
        .map_err(|_| anyhow::anyhow!("orchestration projection closed"))
}

pub(super) async fn publish_active(
    sink: &ProjectionSender,
    update: OrchestrationUpdate,
) -> anyhow::Result<()> {
    if sink.cancellation.is_cancelled() {
        return Err(anyhow::anyhow!("orchestration turn cancelled"));
    }
    publish(sink, update).await
}

pub(super) async fn publish_usage(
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

pub(super) fn expand_message(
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
                        usage.register_child(&update.session_id, child_id)
                    })
            } else {
                Vec::new()
            };
            let mut result = Vec::with_capacity(1 + changes.len());
            result.push(update);
            result.append(&mut changes);
            result
        }
    }
}

pub(super) async fn deliver(
    message: ProjectionMessage,
    usage: &mut UsageRollup,
    output: &mut impl AsyncFnMut(OrchestrationUpdate) -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    for change in expand_message(message, usage) {
        output(change).await?;
    }
    Ok(())
}

pub struct OrchestrationUpdate {
    pub session_id: String,
    pub update: Value,
}

pub fn scoped(session_id: &str, update: Value) -> OrchestrationUpdate {
    OrchestrationUpdate {
        session_id: session_id.to_owned(),
        update,
    }
}

pub fn subagent(
    projection_id: &str,
    title: &str,
    cwd: &str,
    state: &str,
    stop_reason: Option<&str>,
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

pub fn agent_text(text: &str) -> Value {
    json!({
        "sessionUpdate":"agent_message_chunk",
        "messageId":Uuid::new_v4().to_string(),
        "content":{"type":"text","text":text},
    })
}
