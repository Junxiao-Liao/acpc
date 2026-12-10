use std::collections::BTreeMap;

use acpc_protocol::approvals::PermissionCard;
use acpc_protocol::capabilities::{HarnessLoginStatus, ResearchDepth, SessionControls};
use acpc_protocol::elicitation::ElicitationCard;
use acpc_protocol::events::{Event, SessionEvent};
use serde_json::Value;
use uuid::Uuid;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TranscriptRole {
    User,
    Assistant,
    Tool,
    System,
}

#[derive(Clone)]
pub struct TranscriptItem {
    pub role: TranscriptRole,
    pub text: String,
}

#[derive(Clone)]
pub struct WorkerCard {
    pub id: String,
    pub status: String,
    pub summary: String,
}

#[derive(Clone)]
pub enum Overlay {
    Help,
    ModelSearch {
        query: String,
        selected: usize,
    },
    SwitchHarness {
        harnesses: Vec<String>,
        selected: usize,
    },
    Research {
        depth: ResearchDepth,
        topic: String,
    },
    Login {
        harness: String,
        status: HarnessLoginStatus,
    },
    Form {
        decision_id: Uuid,
        message: String,
        json_input: String,
    },
}

pub struct TuiState {
    pub logical_session_id: Uuid,
    pub harness: String,
    pub tier_label: String,
    pub bridge_active: bool,
    pub controls: SessionControls,
    pub transcript: Vec<TranscriptItem>,
    pub streaming_assistant: String,
    pub workers: BTreeMap<String, WorkerCard>,
    pub usage_summary: String,
    pub show_workers_pane: bool,
    pub active_turn: Option<Uuid>,
    pub queued_count: usize,
    pub pending_permissions: Vec<PermissionCard>,
    pub pending_forms: Vec<ElicitationCard>,
    pub overlay: Option<Overlay>,
    pub composer: String,
    pub history: Vec<String>,
    pub history_index: Option<usize>,
    pub scroll_from_bottom: u16,
    pub notice: String,
    pub last_seq: i64,
}

impl TuiState {
    pub fn new(
        logical_session_id: Uuid,
        harness: String,
        tier_label: String,
        bridge_active: bool,
        controls: SessionControls,
    ) -> Self {
        let show_workers_pane = tier_label != "1-tier";
        Self {
            logical_session_id,
            harness,
            tier_label,
            bridge_active,
            controls,
            transcript: Vec::new(),
            streaming_assistant: String::new(),
            workers: BTreeMap::new(),
            usage_summary: String::new(),
            show_workers_pane,
            active_turn: None,
            queued_count: 0,
            pending_permissions: Vec::new(),
            pending_forms: Vec::new(),
            overlay: None,
            composer: String::new(),
            history: Vec::new(),
            history_index: None,
            scroll_from_bottom: 0,
            notice: String::new(),
            last_seq: 0,
        }
    }

    pub fn push_system(&mut self, text: impl Into<String>) {
        self.flush_streaming();
        self.transcript.push(TranscriptItem {
            role: TranscriptRole::System,
            text: text.into(),
        });
    }

    pub fn apply_event(&mut self, record: &SessionEvent) {
        if record.seq <= self.last_seq {
            return;
        }
        self.last_seq = record.seq;
        match &record.event {
            Event::SessionCreated => {}
            Event::HarnessBound { harness_id, .. } => {
                self.harness = harness_id.clone();
            }
            Event::HandoffCompiled {
                from_harness,
                to_harness,
                summarized,
            } => {
                let kind = if *summarized { "summarized" } else { "digest" };
                self.push_system(format!(
                    "Switched {from_harness} -> {to_harness} ({kind} handoff)"
                ));
            }
            Event::PromptQueued { .. } => {
                self.queued_count = self.queued_count.saturating_add(1);
            }
            Event::PromptSubmitted { text, turn_id } => {
                self.flush_streaming();
                self.queued_count = self.queued_count.saturating_sub(1);
                self.active_turn = *turn_id;
                self.transcript.push(TranscriptItem {
                    role: TranscriptRole::User,
                    text: text.clone(),
                });
            }
            Event::AgentUpdate { update } => {
                self.controls.apply_session_update(update);
                self.apply_agent_update(update);
            }
            Event::OrchestrationUpdate { session_id, update } => {
                self.apply_orchestration_update(session_id, update);
            }
            Event::PromptCancelRequested { .. } => {
                self.notice = "Cancellation requested...".to_owned();
            }
            Event::PromptCancelled { .. } => {
                self.flush_streaming();
                self.active_turn = None;
                self.push_system("Turn cancelled.");
            }
            Event::PromptFinished { .. } => {
                self.flush_streaming();
                self.active_turn = None;
            }
            Event::PromptFailed { .. } => {
                self.flush_streaming();
                self.active_turn = None;
                self.push_system("Turn failed.");
            }
            Event::QueuedPromptDiscarded { .. } => {
                self.queued_count = self.queued_count.saturating_sub(1);
            }
            Event::PermissionRequested { card } => {
                self.pending_permissions.push(card.clone());
                self.notice = "Permission approval required.".to_owned();
            }
            Event::PermissionResolved { decision_id, .. } => {
                self.pending_permissions
                    .retain(|card| card.decision_id != *decision_id);
            }
            Event::ElicitationRequested { card } => {
                self.pending_forms.push(card.clone());
                self.notice = "Form input required (press Ctrl+F).".to_owned();
            }
            Event::ElicitationResolved { decision_id, .. } => {
                self.pending_forms
                    .retain(|card| card.decision_id != *decision_id);
                if let Some(Overlay::Form {
                    decision_id: open_id,
                    ..
                }) = &self.overlay
                    && open_id == decision_id
                {
                    self.overlay = None;
                }
            }
        }
    }

    fn flush_streaming(&mut self) {
        if !self.streaming_assistant.is_empty() {
            let text = std::mem::take(&mut self.streaming_assistant);
            self.transcript.push(TranscriptItem {
                role: TranscriptRole::Assistant,
                text,
            });
        }
    }

    fn apply_agent_update(&mut self, update: &Value) {
        let kind = update
            .get("sessionUpdate")
            .and_then(Value::as_str)
            .unwrap_or("");
        match kind {
            "agent_message_chunk" => {
                if let Some(text) = update
                    .get("content")
                    .and_then(|value| value.get("text"))
                    .and_then(Value::as_str)
                {
                    self.streaming_assistant.push_str(text);
                }
            }
            "agent_message" => {
                if let Some(text) = update
                    .get("content")
                    .and_then(|value| value.get("text"))
                    .and_then(Value::as_str)
                {
                    self.streaming_assistant = text.to_owned();
                }
            }
            "tool_call" | "tool_call_update" => {
                let title = update
                    .get("title")
                    .or_else(|| update.get("name"))
                    .and_then(Value::as_str)
                    .unwrap_or("tool");
                let status = update
                    .get("status")
                    .and_then(Value::as_str)
                    .unwrap_or("running");
                self.flush_streaming();
                self.transcript.push(TranscriptItem {
                    role: TranscriptRole::Tool,
                    text: format!("[{status}] {title}"),
                });
            }
            "usage_update" => {
                self.update_usage_summary(update);
            }
            _ => {}
        }
    }

    fn apply_orchestration_update(&mut self, session_id: &str, update: &Value) {
        let kind = update
            .get("sessionUpdate")
            .and_then(Value::as_str)
            .unwrap_or("");
        match kind {
            "subagent_update" => {
                self.show_workers_pane = true;
                let id = update
                    .get("subagentId")
                    .or_else(|| update.get("worker"))
                    .and_then(Value::as_str)
                    .unwrap_or(session_id)
                    .to_owned();
                let status = update
                    .get("status")
                    .and_then(Value::as_str)
                    .unwrap_or("running")
                    .to_owned();
                let summary = update
                    .get("summary")
                    .or_else(|| update.get("title"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned();
                self.workers.insert(
                    id.clone(),
                    WorkerCard {
                        id,
                        status,
                        summary,
                    },
                );
            }
            "session_message" => {
                self.show_workers_pane = true;
                if let Some(text) = update
                    .get("content")
                    .and_then(|value| value.get("text"))
                    .and_then(Value::as_str)
                {
                    let entry = self
                        .workers
                        .entry(session_id.to_owned())
                        .or_insert_with(|| WorkerCard {
                            id: session_id.to_owned(),
                            status: "active".to_owned(),
                            summary: String::new(),
                        });
                    entry.summary = text.chars().take(120).collect();
                }
            }
            "usage_update" => {
                self.update_usage_summary(update);
            }
            "agent_message_chunk" | "agent_message" => {
                self.apply_agent_update(update);
            }
            _ => {}
        }
    }

    fn update_usage_summary(&mut self, update: &Value) {
        let used = update.get("used").and_then(Value::as_u64);
        let size = update.get("size").and_then(Value::as_u64);
        let cost = update.get("cost").and_then(|value| {
            let amount = value.get("amount").and_then(Value::as_f64)?;
            let currency = value
                .get("currency")
                .and_then(Value::as_str)
                .unwrap_or("USD");
            Some(format!("{amount:.4} {currency}"))
        });
        let mut parts = Vec::new();
        if let (Some(used), Some(size)) = (used, size) {
            parts.push(format!("ctx {used}/{size}"));
        } else if let Some(used) = used {
            parts.push(format!("ctx {used}"));
        }
        if let Some(cost) = cost {
            parts.push(cost);
        }
        if !parts.is_empty() {
            self.usage_summary = parts.join(" | ");
        }
    }
}
