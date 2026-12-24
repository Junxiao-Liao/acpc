use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use acpc_core::ActiveOrchestration;
use acpc_protocol::approvals::PermissionCard;
use acpc_protocol::capabilities::SessionControls;
use acpc_protocol::elicitation::ElicitationCard;
use acpc_protocol::events::SessionEvent;
use acpc_protocol::local_sessions::LocalSessionSummary;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use uuid::Uuid;

use rust_i18n::t;

use crate::strings::app;
use crate::tui_app::background::{PendingOp, PendingOpKind, SetupSnapshot};
use crate::tui_app::editor::ComposerEditor;
use crate::tui_app::history_view::SessionHistoryView;
use crate::tui_app::overlay_state::Overlay;
use crate::tui_app::screen_selection::ScreenSelection;
use crate::tui_app::selection::{DragSelection, RenderedLine};
use crate::tui_app::ui_chrome::{DividerId, HitMap, HitTarget, ScrollZone};
use crate::tui_app::worker_tree::{WorkerKey, WorkerNode};

#[derive(Clone, PartialEq, Eq)]
pub struct ToolDiff {
    pub path: String,
    pub old_text: String,
    pub new_text: String,
    pub patch: String,
}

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
        kind: Option<String>,
        input: Option<String>,
        output: String,
        exit_code: Option<i32>,
        command: Option<String>,
        target: Option<String>,
        locations: Vec<String>,
        diffs: Vec<ToolDiff>,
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
    pub expanded_tool_cards: BTreeSet<String>,
    pub focused_tool_card: Option<String>,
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
    pub workers_area: Option<Rect>,
    pub start_line: usize,
    pub total_lines: usize,
    pub transcript_cache: TranscriptCache,
    pub frame_buffer: Option<Buffer>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WorkersFocus {
    #[default]
    None,
    Badge,
    List,
}

#[derive(Clone, Default)]
pub struct TerminalStream {
    pub command: Option<String>,
    pub output: Vec<u8>,
    pub has_output: bool,
    pub exit_code: Option<i32>,
    pub exited: bool,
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
    pub bridge_reconnecting: bool,
    pub bridge_auth_failed: bool,
    pub controls: SessionControls,
    pub transcript: Vec<TranscriptItem>,
    pub expanded_transcript_folds: BTreeSet<usize>,
    pub expanded_streaming_thoughts: BTreeSet<String>,
    pub expanded_tool_cards: BTreeSet<String>,
    pub focused_tool_card: Option<String>,
    pub full_detail: bool,
    pub streaming_assistant: String,
    pub streaming_thought: String,
    pub streaming_actor: Option<String>,
    pub form_cards: std::collections::HashMap<Uuid, String>,
    pub streaming_message_id: Option<String>,
    pub message_positions: BTreeMap<String, usize>,
    pub terminal_streams: HashMap<String, TerminalStream>,
    pub terminal_tool_calls: HashMap<String, String>,
    pub worker_streaming: BTreeMap<String, WorkerStreaming>,
    pub binding_start_index: usize,
    pub workers: BTreeMap<WorkerKey, WorkerNode>,
    pub worker_selected: Option<WorkerKey>,
    pub workers_focus: WorkersFocus,
    pub workers_scroll: usize,
    pub usage_summary: String,
    pub workers_split_pct: u16,
    pub connect_split_pct: u16,
    pub active_turn: Option<Uuid>,
    pub turn_started_at: Option<Instant>,
    pub tick: u64,
    pub queued_count: usize,
    pub queued_prompt_rows: HashMap<Uuid, usize>,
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
    pub history_store: Option<acpc_core::LocalEventStore>,
    pub file_index: Option<std::sync::Arc<Vec<String>>>,
    pub file_index_loading: bool,
    pub file_index_loaded_at: Option<std::time::Instant>,
    pub file_popup_selected: usize,
    pub file_popup_dismissed: Option<(usize, String)>,
    pub follow_tail: bool,
    pub scroll_top: usize,
    pub notice: String,
    pub toast: Option<Toast>,
    pub pending_op: Option<PendingOp>,
    pub next_op_id: u64,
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
            bridge_reconnecting: false,
            bridge_auth_failed: false,
            controls: SessionControls::default(),
            transcript: Vec::new(),
            expanded_transcript_folds: BTreeSet::new(),
            expanded_streaming_thoughts: BTreeSet::new(),
            expanded_tool_cards: BTreeSet::new(),
            focused_tool_card: None,
            full_detail: false,
            streaming_assistant: String::new(),
            streaming_thought: String::new(),
            streaming_actor: None,
            form_cards: std::collections::HashMap::new(),
            streaming_message_id: None,
            message_positions: BTreeMap::new(),
            terminal_streams: HashMap::new(),
            terminal_tool_calls: HashMap::new(),
            worker_streaming: BTreeMap::new(),
            binding_start_index: 0,
            workers: BTreeMap::new(),
            worker_selected: None,
            workers_focus: WorkersFocus::None,
            workers_scroll: 0,
            usage_summary: String::new(),
            workers_split_pct: 70,
            connect_split_pct: 48,
            active_turn: None,
            turn_started_at: None,
            tick: 0,
            queued_count: 0,
            queued_prompt_rows: HashMap::new(),
            pending_permissions: Vec::new(),
            approval_selected: 0,
            approval_shown_at: None,
            pending_forms: Vec::new(),
            form_minimized: false,
            overlay: None,
            editor: ComposerEditor::default(),
            slash_selected: 0,
            history: Vec::new(),
            history_store: None,
            file_index: None,
            file_index_loading: false,
            file_index_loaded_at: None,
            file_popup_selected: 0,
            file_popup_dismissed: None,
            history_index: None,
            follow_tail: true,
            scroll_top: 0,
            notice: String::new(),
            toast: None,
            pending_op: None,
            next_op_id: 1,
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

    pub fn transcript_top(&self, metrics: &RenderMetrics) -> usize {
        let max_scroll = metrics
            .total_lines
            .saturating_sub(metrics.transcript_area.height as usize);
        if self.follow_tail {
            max_scroll
        } else {
            self.scroll_top.min(max_scroll)
        }
    }

    pub fn scroll_transcript_by(&mut self, metrics: &RenderMetrics, delta: isize) {
        let max_scroll = metrics
            .total_lines
            .saturating_sub(metrics.transcript_area.height as usize);
        let current = self.transcript_top(metrics);
        if delta < 0 {
            self.follow_tail = false;
            self.scroll_top = current.saturating_sub(delta.unsigned_abs());
        } else {
            let next = current.saturating_add(delta as usize).min(max_scroll);
            self.scroll_top = next;
            self.follow_tail = next >= max_scroll;
        }
    }

    pub fn scroll_transcript_to(&mut self, top: usize, metrics: &RenderMetrics) {
        let max_scroll = metrics
            .total_lines
            .saturating_sub(metrics.transcript_area.height as usize);
        self.scroll_top = top.min(max_scroll);
        self.follow_tail = self.scroll_top >= max_scroll;
    }

    pub fn scroll_transcript_bottom(&mut self) {
        self.follow_tail = true;
    }

    pub fn transcript_unread_lines(&self, metrics: &RenderMetrics) -> usize {
        if self.follow_tail {
            return 0;
        }
        let max_scroll = metrics
            .total_lines
            .saturating_sub(metrics.transcript_area.height as usize);
        max_scroll.saturating_sub(self.scroll_top.min(max_scroll))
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
        if self
            .pending_op
            .as_ref()
            .is_some_and(|op| matches!(op.kind, PendingOpKind::LoadingSetup))
        {
            return false;
        }
        if let Some(op) = self.pending_op.take() {
            op.cancel.cancel();
            self.set_toast(
                t!(app::OP_CANCELLED, label = op.label).into_owned(),
                ToastKind::Info,
            );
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
        self.expanded_streaming_thoughts.clear();
        self.expanded_tool_cards.clear();
        self.focused_tool_card = None;
        self.streaming_assistant.clear();
        self.streaming_thought.clear();
        self.streaming_actor = None;
        self.streaming_message_id = None;
        self.form_cards.clear();
        self.message_positions.clear();
        self.terminal_streams.clear();
        self.terminal_tool_calls.clear();
        self.binding_start_index = 0;
        self.clear_worker_tree();
        self.usage_summary.clear();
        self.active_turn = None;
        self.turn_started_at = None;
        self.queued_count = 0;
        self.queued_prompt_rows.clear();
        self.pending_permissions.clear();
        self.approval_selected = 0;
        self.approval_shown_at = None;
        self.pending_forms.clear();
        self.form_minimized = false;
        self.follow_tail = true;
        self.scroll_top = 0;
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
        self.workers_focus = WorkersFocus::None;
        self.workers_scroll = 0;
    }

    pub fn tier_summary(&self) -> String {
        match &self.orchestration {
            None => t!(app::TIER_SUMMARY_SOLO).into_owned(),
            Some(active) => match &active.middle {
                Some(middle) => t!(
                    app::TIER_SUMMARY_THREE,
                    lead = self.harness,
                    middle = middle,
                    worker = active.worker
                )
                .into_owned(),
                None => t!(
                    app::TIER_SUMMARY_TWO,
                    lead = self.harness,
                    worker = active.worker
                )
                .into_owned(),
            },
        }
    }

    pub fn push_system(&mut self, text: impl Into<String>) {
        self.flush_streaming();
        self.transcript.push(TranscriptItem::System(text.into()));
        self.bump_transcript();
    }

    pub fn apply_event(&mut self, record: &SessionEvent) {
        crate::tui_app::state_events::apply_event_mode(self, record, true);
    }

    pub fn apply_historical_event(&mut self, record: &SessionEvent) {
        crate::tui_app::state_events::apply_event_mode(self, record, false);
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

    pub fn commit_streaming_thought(&mut self) -> bool {
        if self.streaming_thought.is_empty() {
            return false;
        }
        let expanded = self.expanded_streaming_thoughts.remove("");
        let text = std::mem::take(&mut self.streaming_thought);
        let actor = self
            .streaming_actor
            .clone()
            .or_else(|| crate::tui_app::worker_display::active_actor_label(self));
        let index = self.transcript.len();
        self.transcript.push(TranscriptItem::Thought { text, actor });
        if expanded {
            self.expanded_transcript_folds.insert(index);
        }
        true
    }

    pub fn flush_streaming(&mut self) {
        let mut changed = self.commit_streaming_thought();
        let actor = self
            .streaming_actor
            .clone()
            .or_else(|| crate::tui_app::worker_display::active_actor_label(self));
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
            (Some(used), Some(size)) => {
                parts.push(t!(app::USAGE_CTX_RATIO, used = used, size = size).into_owned())
            }
            (Some(used), None) => parts.push(t!(app::USAGE_CTX, used = used).into_owned()),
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
