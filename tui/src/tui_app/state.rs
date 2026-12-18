use std::collections::{BTreeMap, BTreeSet};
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
use uuid::Uuid;

use crate::tui_app::background::{PendingOp, PendingOpKind, SetupSnapshot};
use crate::tui_app::editor::ComposerEditor;
use crate::tui_app::history_view::SessionHistoryView;
use crate::tui_app::overlay_state::Overlay;
use crate::tui_app::selection::{DragSelection, RenderedLine, ScreenSelection};
use crate::tui_app::ui_chrome::{DividerId, HitMap, HitTarget, ScrollZone};
use crate::tui_app::worker_tree::{WorkerKey, WorkerNode};

#[derive(Clone, PartialEq, Eq)]
pub enum TranscriptItem {
    User(String),
    Assistant {
        text: String,
        actor: Option<String>,
    },
    Thought {
        text: String,
        actor: Option<String>,
    },
    Tool {
        call_id: String,
        title: String,
        status: String,
        actor: Option<String>,
    },
    WorkerAnchor(String),
    System(String),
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
    pub full_detail: bool,
    pub theme_id: Option<crate::tui_app::theme::ThemeId>,
    pub lines: Vec<RenderedLine>,
    pub code_blocks: Vec<String>,
    pub items: Vec<TranscriptItem>,
    pub item_lines: Vec<Vec<RenderedLine>>,
    pub item_blocks: Vec<Vec<String>>,
}

#[derive(Default)]
pub struct RenderMetrics {
    pub hit_map: HitMap,
    pub screen_area: Rect,
    pub transcript_area: Rect,
    pub composer_area: Rect,
    pub start_line: usize,
    pub total_lines: usize,
    pub transcript_cache: TranscriptCache,
    pub frame_buffer: Option<Buffer>,
}

#[derive(Clone, Default)]
pub struct WorkerStreaming {
    pub thought: String,
    pub assistant: String,
    pub message_id: Option<String>,
    pub actor: String,
}

pub struct TuiState {
    pub logical_session_id: Option<Uuid>,
    pub local_cwd: PathBuf,
    pub harness: String,
    pub approval_mode: String,
    pub orchestration: Option<ActiveOrchestration>,
    pub bridge_active: bool,
    pub controls: SessionControls,
    pub transcript: Vec<TranscriptItem>,
    pub expanded_transcript_folds: BTreeSet<usize>,
    pub full_detail: bool,
    pub streaming_assistant: String,
    pub streaming_thought: String,
    pub streaming_actor: Option<String>,
    pub streaming_message_id: Option<String>,
    pub message_positions: BTreeMap<String, usize>,
    pub worker_streaming: BTreeMap<String, WorkerStreaming>,
    pub binding_start_index: usize,
    pub workers: BTreeMap<WorkerKey, WorkerNode>,
    pub worker_selected: Option<WorkerKey>,
    pub workers_focused: bool,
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
    pub form_minimized: bool,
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
    pub session_connected: bool,
    pub session_history: SessionHistoryView,
    pub queued_launch_prompts: Vec<String>,
}

impl TuiState {
    pub fn new(local_cwd: PathBuf) -> Self {
        Self {
            logical_session_id: None,
            local_cwd,
            harness: String::new(),
            approval_mode: "manual".to_owned(),
            orchestration: None,
            bridge_active: false,
            controls: SessionControls::default(),
            transcript: Vec::new(),
            expanded_transcript_folds: BTreeSet::new(),
            full_detail: false,
            streaming_assistant: String::new(),
            streaming_thought: String::new(),
            streaming_actor: None,
            streaming_message_id: None,
            message_positions: BTreeMap::new(),
            worker_streaming: BTreeMap::new(),
            binding_start_index: 0,
            workers: BTreeMap::new(),
            worker_selected: None,
            workers_focused: false,
            workers_scroll: 0,
            usage_summary: String::new(),
            show_workers_pane: false,
            workers_split_pct: 70,
            setup_split_pct: 48,
            active_turn: None,
            turn_started_at: None,
            tick: 0,
            queued_count: 0,
            pending_permissions: Vec::new(),
            approval_selected: 0,
            approval_shown_at: None,
            pending_forms: Vec::new(),
            form_minimized: false,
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
            session_connected: false,
            session_history: SessionHistoryView::default(),
            queued_launch_prompts: Vec::new(),
        }
    }

    pub fn bump_transcript(&mut self) {
        self.transcript_version = self.transcript_version.wrapping_add(1).max(1);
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
        kind: PendingOpKind,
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
            kind,
            label: label.into(),
            started_at: Instant::now(),
            cancel: cancel.clone(),
        });
        (id, cancel)
    }

    pub fn pending_op_kind(&self) -> Option<&PendingOpKind> {
        self.pending_op.as_ref().map(|op| &op.kind)
    }

    pub fn pending_op_blocks_launch(&self) -> bool {
        self.pending_op
            .as_ref()
            .is_some_and(|op| op.kind.blocks_launch())
    }

    pub fn finish_pending_op(&mut self, op_id: u64) -> bool {
        if self.pending_op.as_ref().is_some_and(|op| op.id == op_id) {
            self.pending_op = None;
            return true;
        }
        false
    }

    pub fn cancel_pending_op(&mut self) -> bool {
        if self.pending_op.as_ref().is_some_and(|op| {
            matches!(
                op.kind,
                PendingOpKind::LoadingSetup | PendingOpKind::LoadingModels
            )
        }) {
            return false;
        }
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
        self.expanded_transcript_folds.clear();
        self.streaming_assistant.clear();
        self.streaming_thought.clear();
        self.streaming_actor = None;
        self.streaming_message_id = None;
        self.message_positions.clear();
        self.binding_start_index = 0;
        self.clear_worker_tree();
        self.usage_summary.clear();
        self.active_turn = None;
        self.turn_started_at = None;
        self.queued_count = 0;
        self.pending_permissions.clear();
        self.approval_selected = 0;
        self.approval_shown_at = None;
        self.pending_forms.clear();
        self.form_minimized = false;
        self.scroll_from_bottom = 0;
        self.drag_selection = None;
        self.screen_selection = None;
        self.last_seq = 0;
        self.session_connected = false;
        self.session_history.clear();
        self.bump_transcript();
    }

    pub fn clear_worker_tree(&mut self) {
        self.workers.clear();
        self.worker_selected = None;
        self.workers_focused = false;
        self.workers_scroll = 0;
        self.show_workers_pane = false;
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
        self.apply_event_mode(record, true);
    }

    pub fn apply_historical_event(&mut self, record: &SessionEvent) {
        self.apply_event_mode(record, false);
    }

    fn apply_event_mode(&mut self, record: &SessionEvent, live: bool) {
        if record.seq <= self.last_seq {
            return;
        }
        self.last_seq = record.seq;
        match &record.event {
            Event::SessionCreated => {}
            Event::HarnessBound {
                harness_id,
                model_id,
                ..
            } => {
                self.harness = harness_id.clone();
                if let Some(model) = model_id {
                    self.controls.current_model = Some(model.clone());
                }
                self.flush_streaming();
                self.streaming_message_id = None;
                self.message_positions.clear();
                self.binding_start_index = self.transcript.len();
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
                if live {
                    self.queued_count = self.queued_count.saturating_add(1);
                }
            }
            Event::PromptSubmitted { text, turn_id } => {
                self.flush_streaming();
                if live {
                    self.queued_count = self.queued_count.saturating_sub(1);
                    self.active_turn = *turn_id;
                    if self.turn_started_at.is_none() {
                        self.turn_started_at = Some(Instant::now());
                    }
                }
                self.transcript.push(TranscriptItem::User(text.clone()));
                self.bump_transcript();
            }
            Event::AgentUpdate { update } => {
                self.controls.apply_session_update(update);
                crate::tui_app::state_updates::apply_agent_update(self, update);
            }
            Event::OrchestrationUpdate { session_id, update } => {
                crate::tui_app::state_updates::apply_orchestration_update(
                    self, session_id, update, live,
                );
            }
            Event::PromptCancelRequested { .. } => {
                self.set_toast("Cancelling turn...", ToastKind::Info);
            }
            Event::PromptCancelled { turn_id } => {
                if self.active_turn == Some(*turn_id) || self.active_turn.is_none() {
                    self.flush_streaming();
                    self.active_turn = None;
                    self.turn_started_at = None;
                }
                self.push_system("Turn cancelled.");
            }
            Event::PromptFinished { turn_id } => {
                if turn_id.is_none_or(|id| self.active_turn == Some(id))
                    && self.active_turn.is_some()
                {
                    self.flush_streaming();
                    self.active_turn = None;
                    self.turn_started_at = None;
                }
            }
            Event::PromptFailed { turn_id, reason } => {
                let matches_turn = turn_id.is_none_or(|id| self.active_turn == Some(id));
                if matches_turn {
                    self.flush_streaming();
                    self.active_turn = None;
                    self.turn_started_at = None;
                    match reason.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                        Some(msg) => self.push_system(format!("Turn failed: {msg}")),
                        None => self.push_system("Turn failed."),
                    }
                }
            }
            Event::QueuedPromptDiscarded { .. } => {
                self.queued_count = self.queued_count.saturating_sub(1);
            }
            Event::PermissionRequested { card } => {
                if live {
                    let was_empty = self.pending_permissions.is_empty();
                    self.pending_permissions.push(card.clone());
                    self.approval_selected = 0;
                    if was_empty {
                        self.approval_shown_at = Some(Instant::now());
                    }
                    self.notice = "Permission approval required.".to_owned();
                    self.bump_transcript();
                }
            }
            Event::PermissionResolved { decision_id, .. }
            | Event::PermissionWithdrawn { decision_id } => {
                self.pending_permissions
                    .retain(|card| card.decision_id != *decision_id);
                self.approval_selected = 0;
                self.approval_shown_at = (!self.pending_permissions.is_empty()).then(Instant::now);
                if self.pending_permissions.is_empty()
                    && self.notice == "Permission approval required."
                {
                    self.notice.clear();
                }
                self.bump_transcript();
            }
            Event::ElicitationRequested { card } => {
                if live {
                    self.pending_forms.push(card.clone());
                    self.form_minimized = false;
                    self.notice = "Form input required (press Ctrl+F).".to_owned();
                }
            }
            Event::ElicitationResolved { decision_id, .. } => {
                self.pending_forms
                    .retain(|card| card.decision_id != *decision_id);
                if self.pending_forms.is_empty() {
                    self.form_minimized = false;
                }
                if let Some(Overlay::Form(form)) = &self.overlay
                    && form.decision_id == *decision_id
                {
                    self.overlay = None;
                }
                if self.pending_forms.is_empty()
                    && self.notice == "Form input required (press Ctrl+F)."
                {
                    self.notice.clear();
                }
            }
        }
    }

    pub fn remove_transcript_item(&mut self, index: usize) {
        if index >= self.transcript.len() {
            return;
        }
        self.transcript.remove(index);
        self.expanded_transcript_folds.clear();
        self.message_positions
            .retain(|_, position| *position != index);
        for position in self.message_positions.values_mut() {
            if *position > index {
                *position -= 1;
            }
        }
        if self.binding_start_index > index {
            self.binding_start_index = self.binding_start_index.saturating_sub(1);
        }
        self.bump_transcript();
    }

    pub fn flush_streaming(&mut self) {
        let mut changed = false;
        let actor = self
            .streaming_actor
            .clone()
            .or_else(|| crate::tui_app::worker_display::active_actor_label(self));
        if !self.streaming_thought.is_empty() {
            let text = std::mem::take(&mut self.streaming_thought);
            self.transcript.push(TranscriptItem::Thought {
                text,
                actor: actor.clone(),
            });
            changed = true;
        }
        if !self.streaming_assistant.is_empty() {
            let text = std::mem::take(&mut self.streaming_assistant);
            let index = self.transcript.len();
            self.transcript
                .push(TranscriptItem::Assistant { text, actor });
            if let Some(id) = self.streaming_message_id.take() {
                self.message_positions.insert(id, index);
            }
            changed = true;
        }
        if changed {
            self.streaming_actor = None;
            self.bump_transcript();
        }
    }

    pub fn update_usage_summary(&mut self, update: &serde_json::Value) {
        let used = update.get("used").and_then(serde_json::Value::as_u64);
        let size = update.get("size").and_then(serde_json::Value::as_u64);
        let partial = if update
            .get("partial_cost")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false)
        {
            "~"
        } else {
            ""
        };
        let cost = update.get("cost").and_then(|value| {
            let amount = value.get("amount").and_then(serde_json::Value::as_f64)?;
            let currency = value
                .get("currency")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("USD");
            Some(format!("{partial}{amount:.4} {currency}"))
        });
        let mut parts = Vec::new();
        match (used, size) {
            (Some(used), Some(size)) => parts.push(format!("ctx {used}/{size}")),
            (Some(used), None) => parts.push(format!("ctx {used}")),
            _ => {}
        }
        if let Some(cost) = cost {
            parts.push(cost);
        }
        if !parts.is_empty() {
            self.usage_summary = parts.join(" · ");
        }
    }
}
