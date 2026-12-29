use std::path::PathBuf;
use std::time::Instant;

use acpc_core::{LocalEventStore, LocalSettings};
use acpc_protocol::capabilities::SessionControls;
use acpc_protocol::events::{NextTurnSettings, SessionEvent};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use tokio::sync::mpsc;
use uuid::Uuid;

use rust_i18n::t;

use crate::strings::app;
use crate::tui_app::background::{PendingOp, PendingOpKind};
use crate::tui_app::render::tools::images::ToolImage;
use crate::tui_app::render_approval::WrappedApproval;
use crate::tui_app::render_worker_inspector::InspectedWorker;
use crate::tui_app::session_ops::{LaunchOp, SessionBgResult};
use crate::tui_app::state::pending_approvals::PendingApprovals;
use crate::tui_app::state::session::WaitingPrompt;
use crate::tui_app::state::{ToastKind, TranscriptCache, Usage};
use crate::tui_app::submitted_prompt::SubmittedPrompt;
use crate::tui_app::ui_chrome::HitMap;
use crate::worker_status::WorkerStatus;

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct ToolDiff {
    pub path: String,
    pub added: usize,
    pub removed: usize,
    pub lines: Vec<ChangedLine>,
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct ChangedLine {
    pub kind: ChangedLineKind,
    pub text: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ChangedLineKind {
    Added,
    Removed,
    Context,
    Unchanged(usize),
    Hunk,
    File,
}

#[derive(Clone, Default, PartialEq, Eq)]
pub(crate) struct ToolCall {
    pub call_id: String,
    pub title: String,
    pub status: String,
    pub actor: Option<String>,
    pub kind: Option<String>,
    pub input: Option<String>,
    pub output: String,
    pub exit_code: Option<i32>,
    pub command: Option<String>,
    pub target: Option<String>,
    pub locations: Vec<String>,
    pub diffs: Vec<ToolDiff>,
    pub images: Vec<ToolImage>,
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct WorkerReport {
    pub worker: String,
    pub name: String,
    pub text: String,
    pub end: Option<WorkerStatus>,
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) enum TranscriptItem {
    User(String),
    Assistant { text: String, actor: Option<String> },
    Thought { text: String, actor: Option<String> },
    Tool(Box<ToolCall>),
    WorkerMessage(Box<WorkerReport>),
    WorkerAnchor(String),
    Research(Uuid),
    Plan(Vec<PlanStep>),
    System(String),
    Error(String),
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct PlanStep {
    pub text: String,
    pub status: String,
}

#[derive(Default)]
pub(crate) struct RenderMetrics {
    pub hit_map: HitMap,
    pub screen_area: Rect,
    pub transcript_area: Rect,
    pub composer_area: Rect,
    pub workers_area: Option<Rect>,
    pub start_line: usize,
    pub total_lines: usize,
    pub transcript_cache: TranscriptCache,
    pub inspected_worker: Option<InspectedWorker>,
    pub wrapped_approval: Option<WrappedApproval>,
    pub frame_buffer: Option<Buffer>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum WorkersFocus {
    #[default]
    None,
    Badge,
    List,
}

#[derive(Clone, Default)]
pub(crate) struct TerminalStream {
    pub command: Option<String>,
    pub output: Vec<u8>,
    pub has_output: bool,
    pub exit_code: Option<i32>,
    pub exited: bool,
}

pub(crate) struct TuiState {
    pub session: crate::tui_app::state::session::SessionState,
    pub streaming: crate::tui_app::state::streaming::StreamingState,
    pub composer: crate::tui_app::state::composer::ComposerState,
    pub viewport: crate::tui_app::state::viewport::ViewportState,
    pub overlay: crate::tui_app::state::overlay::OverlayState,
    pub notifications: crate::tui_app::state::notifications::NotificationState,
}

impl TuiState {
    pub(crate) fn new(local_cwd: PathBuf) -> Self {
        let session = crate::tui_app::state::session::SessionState {
            local_cwd,
            approval_mode: "manual".to_owned(),
            ..Default::default()
        };
        Self {
            session,
            streaming: Default::default(),
            composer: Default::default(),
            viewport: Default::default(),
            overlay: Default::default(),
            notifications: Default::default(),
        }
    }

    pub(crate) fn transcript_top(&self, metrics: &RenderMetrics) -> usize {
        let max_scroll = metrics
            .total_lines
            .saturating_sub(metrics.transcript_area.height as usize);
        if self.viewport.follow_tail {
            max_scroll
        } else {
            self.viewport.scroll_top.min(max_scroll)
        }
    }

    pub(crate) fn scroll_transcript_by(&mut self, metrics: &RenderMetrics, delta: isize) {
        let max_scroll = metrics
            .total_lines
            .saturating_sub(metrics.transcript_area.height as usize);
        let current = self.transcript_top(metrics);
        if delta < 0 {
            self.viewport.follow_tail = false;
            self.viewport.scroll_top = current.saturating_sub(delta.unsigned_abs());
        } else {
            let next = current.saturating_add(delta as usize).min(max_scroll);
            self.viewport.scroll_top = next;
            self.viewport.follow_tail = next >= max_scroll;
        }
    }

    pub(crate) fn scroll_transcript_to(&mut self, top: usize, metrics: &RenderMetrics) {
        let max_scroll = metrics
            .total_lines
            .saturating_sub(metrics.transcript_area.height as usize);
        self.viewport.scroll_top = top.min(max_scroll);
        self.viewport.follow_tail = self.viewport.scroll_top >= max_scroll;
    }

    pub(crate) fn scroll_transcript_bottom(&mut self) {
        self.viewport.follow_tail = true;
    }

    pub(crate) fn transcript_lines_below(&self, metrics: &RenderMetrics) -> usize {
        if self.viewport.follow_tail {
            return 0;
        }
        let max_scroll = metrics
            .total_lines
            .saturating_sub(metrics.transcript_area.height as usize);
        max_scroll.saturating_sub(self.viewport.scroll_top.min(max_scroll))
    }

    pub(crate) fn toggle_transcript_detail(&mut self) {
        self.streaming.full_detail = !self.streaming.full_detail;
        self.bump_transcript();
        let detail = if self.streaming.full_detail {
            app::TRANSCRIPT_FULL
        } else {
            app::TRANSCRIPT_CONCISE
        };
        self.set_toast(t!(detail), ToastKind::Info);
    }

    pub(crate) fn bump_transcript(&mut self) {
        self.streaming.transcript_version =
            self.streaming.transcript_version.wrapping_add(1).max(1);
    }

    pub(crate) fn bump_streamed_text(&mut self) {
        self.streaming.streamed_version = self.streaming.streamed_version.wrapping_add(1);
    }

    pub(crate) fn start_pending_op(
        &mut self,
        kind: PendingOpKind,
        label: impl Into<String>,
    ) -> (u64, tokio_util::sync::CancellationToken) {
        if let Some(prev) = self
            .notifications
            .pending_op
            .take_if(|op| !op.kind.saves_settings() && !op.kind.changes_live_session())
        {
            prev.cancel.cancel();
        }
        let op = self.new_pending_op(kind, label);
        let started = (op.id, op.cancel.clone());
        self.notifications.pending_op = Some(op);
        started
    }

    fn new_pending_op(&mut self, kind: PendingOpKind, label: impl Into<String>) -> PendingOp {
        if !kind.uses_scoped_indicator() {
            self.notifications.toast = None;
        }
        let id = self.notifications.next_op_id;
        self.notifications.next_op_id = self.notifications.next_op_id.wrapping_add(1).max(1);
        PendingOp {
            id,
            kind,
            label: label.into(),
            started_at: Instant::now(),
            cancel: tokio_util::sync::CancellationToken::new(),
        }
    }

    pub(crate) fn start_launch(
        &mut self,
        harness: Option<String>,
        label: impl Into<String>,
        store: &LocalEventStore,
        results: &mpsc::UnboundedSender<SessionBgResult>,
    ) -> LaunchOp {
        self.session.started_for_commands = false;
        let op = self.new_pending_op(PendingOpKind::StartingSession(harness), label);
        let (op_id, cancel) = (op.id, op.cancel.clone());
        if let Some(previous) = self.notifications.launch.replace(op) {
            previous.cancel.cancel();
        }
        LaunchOp {
            op_id,
            cancel,
            stopping_session: self.session.stopping_session.take(),
            store: store.clone(),
            named_tiers: self
                .session
                .orchestration
                .clone()
                .filter(|_| self.session.tiers_named_on_command_line),
            results: results.clone(),
        }
    }

    pub(crate) fn follow_saved_tiers(&mut self, settings: &LocalSettings) {
        if !self.session.tiers_named_on_command_line {
            self.session.orchestration = settings.active_orchestration();
        }
    }

    pub(crate) fn open_session_id(&self) -> Option<Uuid> {
        self.session
            .logical_session_id
            .filter(|_| self.session.session_connected || self.session_is_starting())
    }

    pub(crate) fn pending_op_kind(&self) -> Option<&PendingOpKind> {
        self.notifications.pending_op.as_ref().map(|op| &op.kind)
    }

    pub(crate) fn session_is_starting(&self) -> bool {
        self.notifications.launch.is_some()
    }

    pub(crate) fn is_starting(&self, op_id: u64) -> bool {
        let launch = self.notifications.launch.as_ref();
        launch.is_some_and(|op| op.id == op_id)
    }

    pub(crate) fn name_starting_harness(&mut self, harness: &str) {
        if let Some(launch) = self.notifications.launch.as_mut() {
            launch.kind = PendingOpKind::StartingSession(Some(harness.to_owned()));
        }
    }

    pub(crate) fn shows_conversation(&self, id: Uuid) -> bool {
        self.session.logical_session_id == Some(id) && self.session.last_seq > 0
    }

    pub(crate) fn starting_harness(&self) -> Option<&str> {
        match &self.notifications.launch.as_ref()?.kind {
            PendingOpKind::StartingSession(harness) => harness.as_deref(),
            _ => None,
        }
    }

    pub(crate) fn starting_harness_is_outdated(&self) -> bool {
        !self.session.harness.is_empty()
            && self
                .starting_harness()
                .is_some_and(|starting| starting != self.session.harness)
    }

    pub(crate) fn pending_op_saves_harness(&self) -> bool {
        self.pending_op_kind()
            .is_some_and(PendingOpKind::saves_harness)
    }

    pub(crate) fn pending_op_holds_prompts(&self) -> bool {
        self.session_is_starting()
            || self.session.mode_change.is_some()
            || self
                .pending_op_kind()
                .is_some_and(PendingOpKind::changes_live_session)
    }

    pub(crate) fn return_prompts_no_longer_held(&mut self) {
        if !self.pending_op_holds_prompts() {
            self.return_queued_prompts();
        }
    }

    pub(crate) fn hold_prompt(&mut self, prompt: SubmittedPrompt) {
        self.session.queued_launch_prompts.push(prompt);
        self.bump_transcript();
    }

    pub(crate) fn return_queued_prompts(&mut self) {
        let queued = std::mem::take(&mut self.session.queued_launch_prompts);
        self.return_prompts_to_composer(queued);
        self.bump_transcript();
    }

    pub(crate) fn return_waiting_prompts(&mut self) {
        let waiting = std::mem::take(&mut self.session.waiting_prompts);
        self.return_texts_to_composer(waiting.iter().map(WaitingPrompt::as_typed));
        self.bump_transcript();
    }

    pub(crate) fn return_prompts_to_composer(
        &mut self,
        prompts: impl IntoIterator<Item = SubmittedPrompt>,
    ) {
        self.return_texts_to_composer(prompts.into_iter().map(SubmittedPrompt::into_text));
    }

    fn return_texts_to_composer(&mut self, texts: impl Iterator<Item = String>) {
        let unsent = texts.collect::<Vec<_>>().join("\n\n");
        if !unsent.is_empty() {
            self.composer.editor.insert_before_draft(&unsent);
        }
    }

    pub(crate) fn finish_pending_op(&mut self, op_id: u64) -> bool {
        let notifications = &mut self.notifications;
        let finished = [&mut notifications.pending_op, &mut notifications.launch]
            .into_iter()
            .find_map(|running| running.take_if(|op| op.id == op_id));
        finished.is_some()
    }

    pub(crate) fn cancel_pending_op_if(
        &mut self,
        chosen: impl FnOnce(&PendingOpKind) -> bool,
    ) -> bool {
        self.pending_op_kind().is_some_and(chosen) && self.cancel_pending_op()
    }

    pub(crate) fn cancel_pending_op(&mut self) -> bool {
        let Some(op) = self
            .notifications
            .pending_op
            .take_if(|op| op.kind.can_be_cancelled())
        else {
            return false;
        };
        self.overlay.closed_tiers = None;
        self.cancel_op(&op);
        true
    }

    pub(crate) fn cancel_launch(&mut self) -> bool {
        let Some(launch) = self.notifications.launch.take() else {
            return false;
        };
        self.cancel_op(&launch);
        true
    }

    pub(crate) fn stop_launch_silently(&mut self) -> bool {
        let launch = self.notifications.launch.take();
        launch.inspect(|op| op.cancel.cancel()).is_some()
    }

    fn cancel_op(&mut self, op: &PendingOp) {
        op.cancel.cancel();
        self.return_prompts_no_longer_held();
        self.set_toast(
            t!(app::OP_CANCELLED, label = op.label).into_owned(),
            ToastKind::Info,
        );
    }

    pub(crate) fn reset_for_session(
        &mut self,
        logical_session_id: Uuid,
        harness: String,
        controls: SessionControls,
    ) {
        self.notifications.notice.clear();
        self.session.logical_session_id = Some(logical_session_id);
        self.session.branch_point = None;
        self.session.harness = harness;
        self.session.controls = controls;
        self.session.next_turn = NextTurnSettings::default();
        self.streaming.transcript.clear();
        self.streaming.research_runs.clear();
        self.streaming.expanded_transcript_folds.clear();
        self.streaming.streaming_thought_expanded = false;
        self.streaming.expanded_tool_cards.clear();
        self.streaming.focused_transcript_item = None;
        self.streaming.streaming_assistant.clear();
        self.streaming.streaming_thought.clear();
        self.streaming.streaming_actor = None;
        self.streaming.streaming_message_id = None;
        self.overlay.decision_subjects.clear();
        self.streaming.message_positions.clear();
        self.streaming.terminal_streams.clear();
        self.streaming.terminal_tool_calls.clear();
        self.streaming.binding_start_index = 0;
        self.clear_worker_tree();
        self.notifications.usage = Usage::default();
        self.session.active_turn = None;
        self.session.turn_started_at = None;
        self.session.mode_change = None;
        self.session.cancelling_turn = false;
        self.session.waiting_prompts.clear();
        self.overlay.approvals = PendingApprovals::default();
        self.overlay.pending_forms.clear();
        self.overlay.form_minimized = false;
        self.viewport.follow_tail = true;
        self.viewport.scroll_top = 0;
        self.viewport.drag_selection = None;
        self.viewport.screen_selection = None;
        self.session.last_seq = 0;
        self.session.session_connected = false;
        self.session.session_history.clear();
        self.bump_transcript();
    }

    pub(crate) fn clear_worker_tree(&mut self) {
        self.streaming.workers.clear();
        self.streaming.worker_selected = None;
        self.streaming.workers_focus = WorkersFocus::None;
        self.streaming.workers_scroll = 0;
        self.bump_transcript();
    }

    pub(crate) fn apply_event(&mut self, record: &SessionEvent) {
        crate::tui_app::state_events::apply_event_mode(self, record, true);
    }

    pub(crate) fn apply_historical_event(&mut self, record: &SessionEvent) {
        crate::tui_app::state_events::apply_event_mode(self, record, false);
    }

    pub(crate) fn update_usage(&mut self, update: &serde_json::Value) {
        let usage = Usage::read(update);
        if !usage.is_empty() {
            self.notifications.usage = usage;
        }
    }
}
