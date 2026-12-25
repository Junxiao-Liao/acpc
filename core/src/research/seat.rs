use std::time::Duration;

use acpc_protocol::orchestration::{ResearchOperation, Tier};
use serde_json::Value;
use tokio::sync::{mpsc, oneshot};

use super::limits::ResearchLimits;
use crate::orchestration::concurrency::WorkClock;

const MESSAGE_CAPACITY: usize = 256;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ResearchRole {
    Lead,
    Researcher,
}

#[derive(Clone)]
pub(crate) struct ResearchSeat {
    pub handle: ResearchHandle,
    pub role: ResearchRole,
}

#[derive(Clone)]
pub(crate) struct ResearchHandle {
    messages: mpsc::Sender<ResearchMessage>,
    pub clock: WorkClock,
    pub limits: ResearchLimits,
}

pub(super) enum ResearchMessage {
    Operation {
        operation: ResearchOperation,
        reply: oneshot::Sender<Result<String, String>>,
    },
    ToolEvent {
        worker: Option<String>,
        update: Value,
    },
    FinalAnswer {
        text: String,
        reply: oneshot::Sender<bool>,
    },
    RunOver,
}

impl ResearchSeat {
    pub(crate) fn new(handle: ResearchHandle, tier: Tier) -> Self {
        let role = match tier {
            Tier::Lead | Tier::Middle => ResearchRole::Lead,
            Tier::Worker => ResearchRole::Researcher,
        };
        Self { handle, role }
    }

    pub(crate) fn may(&self, operation: &ResearchOperation) -> bool {
        self.role == ResearchRole::Lead
            || matches!(operation, ResearchOperation::SavePassage { .. })
    }
}

impl ResearchHandle {
    pub(super) fn new(limits: ResearchLimits) -> (Self, mpsc::Receiver<ResearchMessage>) {
        let (messages, inbox) = mpsc::channel(MESSAGE_CAPACITY);
        let handle = Self {
            messages,
            clock: WorkClock::new(),
            limits,
        };
        (handle, inbox)
    }

    pub(crate) async fn apply(&self, operation: ResearchOperation) -> Result<String, String> {
        let (reply, answered) = oneshot::channel();
        self.send(ResearchMessage::Operation { operation, reply })
            .await;
        answered
            .await
            .unwrap_or_else(|_| Err("this research run is over".to_owned()))
    }

    pub(crate) async fn tool_event(&self, worker: Option<&str>, update: &Value) {
        if matches!(
            update.get("sessionUpdate").and_then(Value::as_str),
            Some("tool_call" | "tool_call_update" | "tool_call_content_chunk")
        ) {
            self.send(ResearchMessage::ToolEvent {
                worker: worker.map(str::to_owned),
                update: update.clone(),
            })
            .await;
        }
    }

    pub(crate) async fn reported_before(&self, final_answer: &str) -> bool {
        let (reply, answered) = oneshot::channel();
        self.send(ResearchMessage::FinalAnswer {
            text: final_answer.to_owned(),
            reply,
        })
        .await;
        answered.await.unwrap_or(false)
    }

    pub(super) async fn run_over(&self) {
        self.send(ResearchMessage::RunOver).await;
    }

    pub(crate) fn seconds_left_for_new_work(&self) -> u64 {
        self.left_for_new_work().as_secs()
    }

    pub(crate) fn new_work_over(&self) -> impl Future<Output = ()> + use<> {
        self.clock.time_used_up(self.left_for_new_work())
    }

    fn left_for_new_work(&self) -> Duration {
        self.limits.new_work.saturating_sub(self.clock.worked())
    }

    async fn send(&self, message: ResearchMessage) {
        let _ = self.messages.send(message).await;
    }
}
