use std::time::SystemTime;

use acpc_protocol::orchestration::Tier;
use acpc_protocol::session_path::absolute_wire_path;
use serde_json::{Value, json};
use tokio::sync::oneshot;
use uuid::Uuid;

use crate::approvals::DecisionBroker;

use crate::orchestration::concurrency::{Rest, SignsOfLife};
use crate::orchestration::usage_rollup::UsageRollup;
use crate::orchestration::usage_update::UsagePatch;
use crate::registry::ConcurrencyLimit;
use crate::turn_queue::Cancellation;

#[derive(Clone)]
pub(crate) struct ProjectionSender {
    pub tx: tokio::sync::mpsc::Sender<ProjectionMessage>,
    pub broker: Option<DecisionBroker>,
    pub cancellation: Cancellation,
    pub signs_of_life: SignsOfLife,
}

pub(crate) enum ProjectionMessage {
    Update(OrchestrationUpdate),
    Usage {
        session_id: String,
        patch: UsagePatch,
    },
    Checkpoint(oneshot::Sender<()>),
}

pub(crate) async fn await_delivery(sink: &ProjectionSender) {
    let (reached, delivered) = oneshot::channel();
    if sink
        .tx
        .send(ProjectionMessage::Checkpoint(reached))
        .await
        .is_ok()
    {
        let _ = delivered.await;
    }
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
        ProjectionMessage::Checkpoint(reached) => {
            let _ = reached.send(());
            Vec::new()
        }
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
    pub tier: Tier,
    pub worker_name: Option<String>,
    pub spawn_seq: u64,
    pub harness_id: Option<String>,
    pub native_session_id: Option<String>,
    pub model_id: Option<String>,
    pub effort: Option<String>,
}

impl ProjectionMeta {
    pub(crate) fn root(session_id: &str) -> Self {
        Self {
            parent_session_id: session_id.to_owned(),
            tier: Tier::Lead,
            worker_name: None,
            spawn_seq: 0,
            harness_id: None,
            native_session_id: None,
            model_id: None,
            effort: None,
        }
    }

    pub(crate) fn child(
        parent_session_id: &str,
        tier: Tier,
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

    pub(crate) fn with_execution(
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

    pub(crate) fn with_native_session(mut self, native_session_id: Option<&str>) -> Self {
        self.native_session_id = native_session_id.map(str::to_owned);
        self
    }
}

pub(crate) fn scoped(session_id: &str, update: Value) -> OrchestrationUpdate {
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
    if let Some(map) = update.as_object_mut() {
        map.insert(
            "parent_session_id".to_owned(),
            json!(meta.parent_session_id),
        );
        map.insert("tier".to_owned(), json!(meta.tier.as_str()));
        if let Some(worker) = &meta.worker_name {
            map.insert("worker_name".to_owned(), json!(worker));
        }
        if meta.spawn_seq != 0 {
            map.insert("spawn_seq".to_owned(), json!(meta.spawn_seq));
        }
        if let Some(harness_id) = &meta.harness_id {
            map.insert("harness_id".to_owned(), json!(harness_id));
        }
        if let Some(native_session_id) = &meta.native_session_id {
            map.insert("native_session_id".to_owned(), json!(native_session_id));
        }
        if let Some(model_id) = &meta.model_id {
            map.insert("model_id".to_owned(), json!(model_id));
        }
        if let Some(effort) = &meta.effort {
            map.insert("effort".to_owned(), json!(effort));
        }
    }
    scoped(session_id, update)
}

pub(crate) fn queued_state(limit: &ConcurrencyLimit) -> Value {
    json!({
        "state":"queued",
        "limit":{
            "harnessId":limit.harness_id,
            "modelId":limit.model_id,
            "maxConcurrent":limit.max_concurrent,
        },
    })
}

pub(crate) fn resting_state(rest: &Rest) -> Value {
    json!({
        "state":"queued",
        "until_ms":milliseconds(rest.until),
        "reason":rest.failure.kind.as_str(),
    })
}

fn milliseconds(time: SystemTime) -> u64 {
    time.duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |since| {
            since.as_millis().min(u128::from(u64::MAX)) as u64
        })
}

pub(crate) fn subagent(
    projection_id: &str,
    title: &str,
    cwd: &str,
    state: Value,
    elapsed_ms: Option<u64>,
) -> Value {
    let mut update = serde_json::Map::new();
    update.insert("sessionUpdate".to_owned(), json!("subagent_update"));
    update.insert("sessionId".to_owned(), json!(projection_id));
    update.insert("title".to_owned(), json!(title));
    update.insert("description".to_owned(), json!("ACP delegated worker"));
    update.insert("state".to_owned(), state);
    if let Some(elapsed_ms) = elapsed_ms {
        update.insert("elapsed_ms".to_owned(), json!(elapsed_ms));
    }
    if absolute_wire_path(cwd) {
        update.insert("cwd".to_owned(), json!(cwd));
    }
    Value::Object(update)
}

pub(crate) fn session_message(sender: &str, recipient: &str, text: &str) -> Value {
    json!({
        "sessionUpdate":"session_message",
        "messageId":Uuid::new_v4().to_string(),
        "senderSessionId":sender,
        "recipientSessionId":recipient,
        "content":[{"type":"text","text":text}],
    })
}
