use acpc_protocol::session_path::absolute_wire_path;
use serde_json::{Value, json};
use uuid::Uuid;

pub(super) type ProjectionSender = tokio::sync::mpsc::Sender<OrchestrationUpdate>;

pub(super) async fn publish(
    sink: &ProjectionSender,
    update: OrchestrationUpdate,
) -> anyhow::Result<()> {
    sink.send(update)
        .await
        .map_err(|_| anyhow::anyhow!("orchestration projection closed"))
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
