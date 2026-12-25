use std::sync::Arc;
use std::time::Duration;

use acpc_protocol::orchestration::{CheckingAgent, ResearchOperation};
use serde_json::Value;
use tokio::sync::{mpsc, oneshot};

use super::added_text::AddedText;
use super::checker::CheckedStatement;
use super::limits::ResearchLimits;
use super::review::AfterAnswer;
use crate::orchestration::concurrency::WorkClock;

const MESSAGE_CAPACITY: usize = 256;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ResearchRole {
    Lead,
    Researcher,
    Checker,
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
    pub added_text: Arc<AddedText>,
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
    KeepDraft {
        answer: String,
    },
    LeadAnswered {
        answer: String,
        reply: oneshot::Sender<AfterAnswer>,
    },
    Checked {
        statements: Vec<CheckedStatement>,
        by: CheckingAgent,
    },
    CheckOver {
        reply: oneshot::Sender<AfterAnswer>,
    },
    RunOver,
}

impl ResearchSeat {
    pub(crate) fn watching_tools_of<'a>(
        &self,
        agent: &'a str,
    ) -> Option<(ResearchHandle, Option<&'a str>)> {
        match self.role {
            ResearchRole::Lead => Some((self.handle.clone(), None)),
            ResearchRole::Researcher => Some((self.handle.clone(), Some(agent))),
            ResearchRole::Checker => None,
        }
    }

    pub(crate) fn may(&self, operation: &ResearchOperation) -> bool {
        match self.role {
            ResearchRole::Lead => true,
            ResearchRole::Researcher => matches!(operation, ResearchOperation::SavePassage { .. }),
            ResearchRole::Checker => false,
        }
    }
}

impl ResearchHandle {
    pub(super) fn new(limits: ResearchLimits) -> (Self, mpsc::Receiver<ResearchMessage>) {
        let (messages, inbox) = mpsc::channel(MESSAGE_CAPACITY);
        let handle = Self {
            messages,
            clock: WorkClock::new(),
            limits,
            added_text: Arc::default(),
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

    pub(crate) async fn keep_draft(&self, answer: String) {
        self.send(ResearchMessage::KeepDraft { answer }).await;
    }

    pub(super) async fn lead_answered(&self, answer: &str) -> AfterAnswer {
        let answer = answer.to_owned();
        self.ask(|reply| ResearchMessage::LeadAnswered { answer, reply })
            .await
    }

    pub(super) async fn checked(&self, statements: Vec<CheckedStatement>, by: CheckingAgent) {
        self.send(ResearchMessage::Checked { statements, by }).await;
    }

    pub(super) async fn check_over(&self) -> AfterAnswer {
        self.ask(|reply| ResearchMessage::CheckOver { reply }).await
    }

    async fn ask(
        &self,
        question: impl FnOnce(oneshot::Sender<AfterAnswer>) -> ResearchMessage,
    ) -> AfterAnswer {
        let (reply, answered) = oneshot::channel();
        self.send(question(reply)).await;
        answered
            .await
            .unwrap_or(AfterAnswer::Over { reported: false })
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
