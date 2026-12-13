use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use acpc_core::ActiveOrchestration;
use acpc_protocol::approvals::PermissionCard;
use acpc_protocol::capabilities::SessionControls;
use acpc_protocol::elicitation::ElicitationCard;
use acpc_protocol::events::{Event, SessionEvent};
use acpc_protocol::local_sessions::LocalSessionSummary;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use serde_json::Value;
use uuid::Uuid;

use crate::tui_app::background::{PendingOp, SetupSnapshot};
use crate::tui_app::editor::ComposerEditor;
use crate::tui_app::overlay_state::Overlay;
use crate::tui_app::selection::{DragSelection, RenderedLine, ScreenSelection};
use crate::tui_app::ui_chrome::{DividerId, HitMap, HitTarget, ScrollZone};

#[derive(Clone)]
pub enum TranscriptItem {
    User(String),
    Assistant(String),
    Thought(String),
    Tool {
        call_id: String,
        title: String,
        status: String,
    },
    System(String),
}

#[derive(Clone)]
pub struct WorkerCard {
    pub title: String,
    pub status: String,
    pub summary: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ToastKind {
    Info,
    Success,
    Error,
}

pub struct Toast {
    pub message: String,
    pub kind: ToastKind,
    pub expires_at: Instant,
}

#[derive(Default)]
pub struct TranscriptCache {
    pub version: u64,
    pub wrap_width: usize,
    pub spinner_tick: Option<u64>,
    pub lines: Vec<RenderedLine>,
    pub code_blocks: Vec<String>,
}

#[derive(Default)]
pub struct RenderMetrics {
    pub hit_map: HitMap,
    pub transcript_area: Rect,
    pub composer_area: Rect,
    pub start_line: usize,
    pub total_lines: usize,
    pub transcript_cache: TranscriptCache,
    pub frame_buffer: Option<Buffer>,
}

pub struct TuiState {
    pub logical_session_id: Option<Uuid>,
    pub local_cwd: PathBuf,
    pub harness: String,
    pub orchestration: Option<ActiveOrchestration>,
    pub bridge_active: bool,
    pub controls: SessionControls,
    pub transcript: Vec<TranscriptItem>,
    pub streaming_assistant: String,
    pub streaming_thought: String,
    pub workers: BTreeMap<String, WorkerCard>,
    pub workers_scroll: usize,
    pub usage_summary: String,
    pub show_workers_pane: bool,
    pub workers_split_pct: u16,
    pub setup_split_pct: u16,
    pub active_turn: Option<Uuid>,
    pub turn_started_at: Option<Instant>,
    pub tick: u64,
    pub queued_count: usize,
    pub pending_permissions: Vec<PermissionCard>,
    pub approval_selected: usize,
    pub approval_shown_at: Option<Instant>,
    pub pending_forms: Vec<ElicitationCard>,
    pub overlay: Option<Overlay>,
    pub editor: ComposerEditor,
    pub slash_selected: usize,
    pub history: Vec<String>,
    pub history_index: Option<usize>,
    pub scroll_from_bottom: usize,
    pub notice: String,
    pub toast: Option<Toast>,
    pub pending_op: Option<PendingOp>,
    pub next_op_id: u64,
    pub copy_mode: bool,
    pub hover_target: Option<HitTarget>,
    pub active_scrollbar_drag: Option<ScrollZone>,
    pub active_divider_drag: Option<DividerId>,
    pub drag_selection: Option<DragSelection>,
    pub screen_selection: Option<ScreenSelection>,
    pub last_ctrl_c: Option<Instant>,
    pub last_seq: i64,
    pub transcript_version: u64,
    pub cached_setup: Option<SetupSnapshot>,
    pub cached_sessions: Vec<LocalSessionSummary>,
}

impl TuiState {
    pub fn new(local_cwd: PathBuf) -> Self {
        Self {
            logical_session_id: None,
            local_cwd,
            harness: String::new(),
            orchestration: None,
            bridge_active: false,
            controls: SessionControls::default(),
            transcript: Vec::new(),
            streaming_assistant: String::new(),
            streaming_thought: String::new(),
            workers: BTreeMap::new(),
            workers_scroll: 0,
            usage_summary: String::new(),
            show_workers_pane: false,
            workers_split_pct: 72,
            setup_split_pct: 48,
            active_turn: None,
            turn_started_at: None,
            tick: 0,
            queued_count: 0,
            pending_permissions: Vec::new(),
            approval_selected: 0,
            approval_shown_at: None,
            pending_forms: Vec::new(),
            overlay: None,
            editor: ComposerEditor::default(),
            slash_selected: 0,
            history: Vec::new(),
            history_index: None,
            scroll_from_bottom: 0,
            notice: String::new(),
            toast: None,
            pending_op: None,
            next_op_id: 1,
            copy_mode: false,
            hover_target: None,
            active_scrollbar_drag: None,
            active_divider_drag: None,
            drag_selection: None,
            screen_selection: None,
            last_ctrl_c: None,
            last_seq: 0,
            transcript_version: 1,
            cached_setup: None,
            cached_sessions: Vec::new(),
        }
    }

    pub fn bump_transcript(&mut self) {
        self.transcript_version = self.transcript_version.wrapping_add(1).max(1);
    }

    pub fn has_live_spinner_in_transcript(&self) -> bool {
        (self.active_turn.is_some() && self.streaming_assistant.is_empty())
            || self.transcript.iter().any(|item| {
                matches!(
                    item,
                    TranscriptItem::Tool { status, .. }
                        if !matches!(status.as_str(), "completed" | "done" | "ok" | "failed" | "error" | "cancelled")
                )
            })
    }

    pub fn set_toast(&mut self, message: impl Into<String>, kind: ToastKind) {
        self.toast = Some(Toast {
            message: message.into(),
            kind,
            expires_at: Instant::now() + Duration::from_secs(4),
        });
    }

    pub fn prune_expired_toast(&mut self) -> bool {
        if self
            .toast
            .as_ref()
            .is_some_and(|toast| Instant::now() >= toast.expires_at)
        {
            self.toast = None;
            return true;
        }
        false
    }

    pub fn start_pending_op(
        &mut self,
        label: impl Into<String>,
    ) -> (u64, tokio_util::sync::CancellationToken) {
        if let Some(prev) = self.pending_op.take() {
            prev.cancel.cancel();
        }
        let id = self.next_op_id;
        self.next_op_id = self.next_op_id.wrapping_add(1).max(1);
        let cancel = tokio_util::sync::CancellationToken::new();
        self.pending_op = Some(PendingOp {
            id,
            label: label.into(),
            started_at: Instant::now(),
            cancel: cancel.clone(),
        });
        (id, cancel)
    }

    pub fn finish_pending_op(&mut self, op_id: u64) -> bool {
        if self.pending_op.as_ref().is_some_and(|op| op.id == op_id) {
            self.pending_op = None;
            return true;
        }
        false
    }

    pub fn cancel_pending_op(&mut self) -> bool {
        if let Some(op) = self.pending_op.take() {
            op.cancel.cancel();
            self.set_toast(format!("Cancelled: {}", op.label), ToastKind::Info);
            return true;
        }
        false
    }

    pub fn approval_in_grace(&self) -> bool {
        self.approval_shown_at.is_some_and(|shown| {
            shown.elapsed()
                < Duration::from_millis(crate::tui_app::frame_scheduler::APPROVAL_GRACE_MS)
        })
    }

    pub fn reset_for_session(
        &mut self,
        logical_session_id: Uuid,
        harness: String,
        controls: SessionControls,
    ) {
        self.logical_session_id = Some(logical_session_id);
        self.harness = harness;
        self.controls = controls;
        self.transcript.clear();
        self.streaming_assistant.clear();
        self.streaming_thought.clear();
        self.workers.clear();
        self.workers_scroll = 0;
        self.usage_summary.clear();
        self.active_turn = None;
        self.turn_started_at = None;
        self.queued_count = 0;
        self.pending_permissions.clear();
        self.approval_selected = 0;
        self.approval_shown_at = None;
        self.pending_forms.clear();
        self.scroll_from_bottom = 0;
        self.drag_selection = None;
        self.screen_selection = None;
        self.last_seq = 0;
        self.bump_transcript();
    }

    pub fn tier_summary(&self) -> String {
        match &self.orchestration {
            None => "1-tier".to_owned(),
            Some(active) => match &active.middle {
                Some(middle) => format!("3-tier ({}→{}→{})", self.harness, middle, active.worker),
                None => format!("2-tier ({}→{})", self.harness, active.worker),
            },
        }
    }

    pub fn push_system(&mut self, text: impl Into<String>) {
        self.flush_streaming();
        self.transcript.push(TranscriptItem::System(text.into()));
        self.bump_transcript();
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
                    "Switched {from_harness} → {to_harness} ({kind} handoff)"
                ));
            }
            Event::PromptQueued { .. } => {
                self.queued_count = self.queued_count.saturating_add(1);
            }
            Event::PromptSubmitted { text, turn_id } => {
                self.flush_streaming();
                self.queued_count = self.queued_count.saturating_sub(1);
                self.active_turn = *turn_id;
                if self.turn_started_at.is_none() {
                    self.turn_started_at = Some(Instant::now());
                }
                self.transcript.push(TranscriptItem::User(text.clone()));
                self.bump_transcript();
            }
            Event::AgentUpdate { update } => {
                self.controls.apply_session_update(update);
                self.apply_agent_update(update);
            }
            Event::OrchestrationUpdate { session_id, update } => {
                self.apply_orchestration_update(session_id, update);
            }
            Event::PromptCancelRequested { .. } => {
                self.set_toast("Cancelling turn...", ToastKind::Info);
            }
            Event::PromptCancelled { .. } => {
                self.flush_streaming();
                self.active_turn = None;
                self.turn_started_at = None;
                self.push_system("Turn cancelled.");
            }
            Event::PromptFinished { .. } => {
                self.flush_streaming();
                self.active_turn = None;
                self.turn_started_at = None;
            }
            Event::PromptFailed { .. } => {
                self.flush_streaming();
                self.active_turn = None;
                self.turn_started_at = None;
                self.push_system("Turn failed.");
            }
            Event::QueuedPromptDiscarded { .. } => {
                self.queued_count = self.queued_count.saturating_sub(1);
            }
            Event::PermissionRequested { card } => {
                let was_empty = self.pending_permissions.is_empty();
                self.pending_permissions.push(card.clone());
                self.approval_selected = 0;
                if was_empty {
                    self.approval_shown_at = Some(Instant::now());
                }
                self.notice = "Permission approval required.".to_owned();
            }
            Event::PermissionResolved { decision_id, .. } => {
                self.pending_permissions
                    .retain(|card| card.decision_id != *decision_id);
                self.approval_selected = 0;
                self.approval_shown_at = (!self.pending_permissions.is_empty()).then(Instant::now);
            }
            Event::ElicitationRequested { card } => {
                self.pending_forms.push(card.clone());
                self.notice = "Form input required (press Ctrl+F).".to_owned();
            }
            Event::ElicitationResolved { decision_id, .. } => {
                self.pending_forms
                    .retain(|card| card.decision_id != *decision_id);
                if let Some(Overlay::Form(form)) = &self.overlay
                    && form.decision_id == *decision_id
                {
                    self.overlay = None;
                }
            }
        }
    }

    pub fn flush_streaming(&mut self) {
        let mut changed = false;
        if !self.streaming_thought.is_empty() {
            let text = std::mem::take(&mut self.streaming_thought);
            self.transcript.push(TranscriptItem::Thought(text));
            changed = true;
        }
        if !self.streaming_assistant.is_empty() {
            let text = std::mem::take(&mut self.streaming_assistant);
            self.transcript.push(TranscriptItem::Assistant(text));
            changed = true;
        }
        if changed {
            self.bump_transcript();
        }
    }

    fn apply_agent_update(&mut self, update: &Value) {
        let kind = update
            .get("sessionUpdate")
            .and_then(Value::as_str)
            .unwrap_or("");
        match kind {
            "agent_thought_chunk" | "agent_thought" => {
                if let Some(text) = update
                    .get("content")
                    .and_then(|v| v.get("text"))
                    .and_then(Value::as_str)
                {
                    if kind == "agent_thought_chunk" {
                        self.streaming_thought.push_str(text);
                    } else {
                        self.streaming_thought = text.to_owned();
                    }
                    self.bump_transcript();
                }
            }
            "agent_message_chunk" | "agent_message" => {
                if !self.streaming_thought.is_empty() {
                    let thought = std::mem::take(&mut self.streaming_thought);
                    self.transcript.push(TranscriptItem::Thought(thought));
                }
                if let Some(text) = update
                    .get("content")
                    .and_then(|v| v.get("text"))
                    .and_then(Value::as_str)
                {
                    if kind == "agent_message_chunk" {
                        self.streaming_assistant.push_str(text);
                    } else {
                        self.streaming_assistant = text.to_owned();
                    }
                    self.bump_transcript();
                }
            }
            "tool_call" | "tool_call_update" => {
                let call_id = update
                    .get("toolCallId")
                    .or_else(|| update.get("id"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned();
                let title = update
                    .get("title")
                    .or_else(|| update.get("name"))
                    .and_then(Value::as_str)
                    .unwrap_or("tool")
                    .to_owned();
                let status = update
                    .get("status")
                    .and_then(Value::as_str)
                    .unwrap_or("running")
                    .to_owned();
                self.flush_streaming();
                if !call_id.is_empty()
                    && let Some(TranscriptItem::Tool {
                        title: existing_title,
                        status: existing_status,
                        ..
                    }) = self.transcript.iter_mut().rev().find(|item| {
                        matches!(item, TranscriptItem::Tool { call_id: id, .. } if id == &call_id)
                    })
                {
                    if title != "tool" {
                        *existing_title = title;
                    }
                    *existing_status = status;
                    self.bump_transcript();
                    return;
                }
                self.transcript.push(TranscriptItem::Tool {
                    call_id,
                    title,
                    status,
                });
                self.bump_transcript();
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
                    .get("sessionId")
                    .or_else(|| update.get("subagentId"))
                    .or_else(|| update.get("worker"))
                    .and_then(Value::as_str)
                    .unwrap_or(session_id)
                    .to_owned();
                let title = update
                    .get("title")
                    .and_then(Value::as_str)
                    .unwrap_or(&id)
                    .to_owned();
                let status = update
                    .get("state")
                    .and_then(|s| s.get("state"))
                    .or_else(|| update.get("status"))
                    .and_then(Value::as_str)
                    .unwrap_or("running")
                    .to_owned();
                let summary = update
                    .get("summary")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned();
                let existing_summary = self
                    .workers
                    .get(&id)
                    .map(|card| card.summary.clone())
                    .unwrap_or_default();
                self.workers.insert(
                    id,
                    WorkerCard {
                        title,
                        status,
                        summary: if summary.is_empty() {
                            existing_summary
                        } else {
                            summary
                        },
                    },
                );
            }
            "session_message" => {
                self.show_workers_pane = true;
                let recipient = update
                    .get("recipientSessionId")
                    .and_then(Value::as_str)
                    .unwrap_or(session_id);
                let sender = update
                    .get("senderSessionId")
                    .and_then(Value::as_str)
                    .unwrap_or(session_id);
                let target_id = if self.workers.contains_key(sender) {
                    sender
                } else {
                    recipient
                };
                let text = update
                    .get("content")
                    .and_then(|value| {
                        value
                            .as_array()
                            .and_then(|arr| arr.first())
                            .and_then(|item| item.get("text"))
                            .or_else(|| value.get("text"))
                    })
                    .and_then(Value::as_str);
                if let Some(text) = text {
                    let entry =
                        self.workers
                            .entry(target_id.to_owned())
                            .or_insert_with(|| WorkerCard {
                                title: target_id.to_owned(),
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
            self.usage_summary = parts.join(" · ");
        }
    }
}
