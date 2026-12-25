use std::collections::BTreeSet;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use acpc_protocol::capabilities::SessionControls;
use acpc_protocol::events::SessionEvent;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use uuid::Uuid;

use rust_i18n::t;

use crate::strings::app;
use crate::tui_app::background::{PendingOp, PendingOpKind};
use crate::tui_app::selection::RenderedLine;
use crate::tui_app::state::{FocusedTranscriptItem, ToastKind};
use crate::tui_app::submitted_prompt::SubmittedPrompt;
use crate::tui_app::ui_chrome::HitMap;

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct ToolDiff {
    pub path: String,
    pub old_text: String,
    pub new_text: String,
    pub patch: String,
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) enum TranscriptItem {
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
    Research(Uuid),
    System(String),
}

#[derive(Default)]
pub(crate) struct TranscriptCache {
    pub version: u64,
    pub wrap_width: usize,
    pub full_detail: bool,
    pub shows_actors: bool,
    pub running_times: Vec<String>,
    pub theme_id: Option<crate::tui_app::theme::ThemeId>,
    pub lines: Vec<RenderedLine>,
    pub expanded_tool_cards: BTreeSet<String>,
    pub focused_transcript_item: Option<FocusedTranscriptItem>,
    pub code_blocks: Vec<String>,
    pub items: Vec<TranscriptItem>,
    pub item_lines: Vec<Vec<RenderedLine>>,
    pub item_blocks: Vec<Vec<String>>,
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

#[derive(Clone, Default)]
pub(crate) struct WorkerStreaming {
    pub thought: String,
    pub assistant: String,
    pub message_id: Option<String>,
    pub actor: String,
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

    pub(crate) fn transcript_unread_lines(&self, metrics: &RenderMetrics) -> usize {
        if self.viewport.follow_tail {
            return 0;
        }
        let max_scroll = metrics
            .total_lines
            .saturating_sub(metrics.transcript_area.height as usize);
        max_scroll.saturating_sub(self.viewport.scroll_top.min(max_scroll))
    }

    pub(crate) fn bump_transcript(&mut self) {
        self.streaming.transcript_version =
            self.streaming.transcript_version.wrapping_add(1).max(1);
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
        let id = self.notifications.next_op_id;
        self.notifications.next_op_id = self.notifications.next_op_id.wrapping_add(1).max(1);
        let cancel = tokio_util::sync::CancellationToken::new();
        self.notifications.pending_op = Some(PendingOp {
            id,
            kind,
            label: label.into(),
            started_at: Instant::now(),
            cancel: cancel.clone(),
        });
        (id, cancel)
    }

    pub(crate) fn pending_op_kind(&self) -> Option<&PendingOpKind> {
        self.notifications.pending_op.as_ref().map(|op| &op.kind)
    }

    pub(crate) fn pending_op_blocks_launch(&self) -> bool {
        self.pending_op_kind()
            .is_some_and(PendingOpKind::blocks_launch)
    }

    pub(crate) fn pending_op_holds_prompts(&self) -> bool {
        self.pending_op_kind()
            .is_some_and(|kind| kind.blocks_launch() || kind.changes_live_session())
    }

    pub(crate) fn return_queued_prompts(&mut self) {
        let queued = std::mem::take(&mut self.session.queued_launch_prompts);
        self.return_prompts_to_composer(queued);
    }

    pub(crate) fn return_prompts_to_composer(
        &mut self,
        prompts: impl IntoIterator<Item = SubmittedPrompt>,
    ) {
        let unsent = prompts
            .into_iter()
            .map(SubmittedPrompt::into_text)
            .collect::<Vec<_>>()
            .join("\n\n");
        if !unsent.is_empty() {
            self.composer.editor.insert_before_draft(&unsent);
        }
    }

    pub(crate) fn finish_pending_op(&mut self, op_id: u64) -> bool {
        if self
            .notifications
            .pending_op
            .as_ref()
            .is_some_and(|op| op.id == op_id)
        {
            self.notifications.pending_op = None;
            return true;
        }
        false
    }

    pub(crate) fn cancel_pending_op(&mut self) -> bool {
        let Some(op) = self
            .notifications
            .pending_op
            .take_if(|op| op.kind.can_be_cancelled())
        else {
            return false;
        };
        op.cancel.cancel();
        self.overlay.closed_tiers = None;
        self.return_queued_prompts();
        self.set_toast(
            t!(app::OP_CANCELLED, label = op.label).into_owned(),
            ToastKind::Info,
        );
        true
    }

    pub(crate) fn approval_in_grace(&self) -> bool {
        self.overlay.approval_shown_at.is_some_and(|shown| {
            shown.elapsed()
                < Duration::from_millis(crate::tui_app::frame_scheduler::APPROVAL_GRACE_MS)
        })
    }

    pub(crate) fn reset_for_session(
        &mut self,
        logical_session_id: Uuid,
        harness: String,
        controls: SessionControls,
    ) {
        self.session.logical_session_id = Some(logical_session_id);
        self.session.harness = harness;
        self.session.controls = controls;
        self.streaming.transcript.clear();
        self.streaming.research_runs.clear();
        self.streaming.expanded_transcript_folds.clear();
        self.streaming.expanded_streaming_thoughts.clear();
        self.streaming.expanded_tool_cards.clear();
        self.streaming.focused_transcript_item = None;
        self.streaming.streaming_assistant.clear();
        self.streaming.streaming_thought.clear();
        self.streaming.streaming_actor = None;
        self.streaming.streaming_message_id = None;
        self.overlay.form_cards.clear();
        self.streaming.message_positions.clear();
        self.streaming.terminal_streams.clear();
        self.streaming.terminal_tool_calls.clear();
        self.streaming.binding_start_index = 0;
        self.clear_worker_tree();
        self.notifications.usage_summary.clear();
        self.session.active_turn = None;
        self.session.turn_started_at = None;
        self.session.queued_count = 0;
        self.session.queued_prompt_rows.clear();
        self.overlay.pending_permissions.clear();
        self.overlay.approval_selected = 0;
        self.overlay.approval_scroll = 0;
        self.overlay.approval_shown_at = None;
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

    pub(crate) fn last_row_is_system(&self, text: &str) -> bool {
        matches!(
            self.streaming.transcript.last(),
            Some(TranscriptItem::System(shown)) if shown == text
        )
    }

    pub(crate) fn push_system(&mut self, text: impl Into<String>) {
        self.flush_streaming();
        self.streaming
            .transcript
            .push(TranscriptItem::System(text.into()));
        self.bump_transcript();
    }

    pub(crate) fn apply_event(&mut self, record: &SessionEvent) {
        crate::tui_app::state_events::apply_event_mode(self, record, true);
    }

    pub(crate) fn apply_historical_event(&mut self, record: &SessionEvent) {
        crate::tui_app::state_events::apply_event_mode(self, record, false);
    }

    pub(crate) fn remove_transcript_item(&mut self, index: usize) -> Option<TranscriptItem> {
        if index >= self.streaming.transcript.len() {
            return None;
        }
        let removed = self.streaming.transcript.remove(index);
        let row_after_removal = |row: usize| if row > index { row - 1 } else { row };
        self.streaming
            .message_positions
            .retain(|_, row| *row != index);
        self.session
            .queued_prompt_rows
            .retain(|_, row| *row != index);
        for row in self
            .streaming
            .message_positions
            .values_mut()
            .chain(self.session.queued_prompt_rows.values_mut())
        {
            *row = row_after_removal(*row);
        }
        self.streaming.expanded_transcript_folds =
            std::mem::take(&mut self.streaming.expanded_transcript_folds)
                .into_iter()
                .filter(|row| *row != index)
                .map(row_after_removal)
                .collect();
        self.streaming.binding_start_index = row_after_removal(self.streaming.binding_start_index);
        self.streaming.focused_transcript_item = self
            .streaming
            .focused_transcript_item
            .take()
            .filter(|focused| *focused != FocusedTranscriptItem::Thought(index))
            .map(|focused| match focused {
                FocusedTranscriptItem::Thought(row) => {
                    FocusedTranscriptItem::Thought(row_after_removal(row))
                }
                tool_card @ FocusedTranscriptItem::ToolCard(_) => tool_card,
            });
        self.bump_transcript();
        Some(removed)
    }

    pub(crate) fn commit_streaming_thought(&mut self) -> bool {
        if self.streaming.streaming_thought.is_empty() {
            return false;
        }
        let expanded = self.streaming.expanded_streaming_thoughts.remove("");
        let text = std::mem::take(&mut self.streaming.streaming_thought);
        let actor = self
            .streaming
            .streaming_actor
            .clone()
            .or_else(|| crate::tui_app::worker_display::active_actor_label(self));
        let index = self.streaming.transcript.len();
        self.streaming
            .transcript
            .push(TranscriptItem::Thought { text, actor });
        if expanded {
            self.streaming.expanded_transcript_folds.insert(index);
        }
        true
    }

    pub(crate) fn flush_streaming(&mut self) {
        let mut changed = self.commit_streaming_thought();
        let actor = self
            .streaming
            .streaming_actor
            .clone()
            .or_else(|| crate::tui_app::worker_display::active_actor_label(self));
        if !self.streaming.streaming_assistant.is_empty() {
            let text = std::mem::take(&mut self.streaming.streaming_assistant);
            let index = self.streaming.transcript.len();
            self.streaming
                .transcript
                .push(TranscriptItem::Assistant { text, actor });
            if let Some(id) = self.streaming.streaming_message_id.take() {
                self.streaming.message_positions.insert(id, index);
            }
            changed = true;
        }
        if changed {
            self.streaming.streaming_actor = None;
            self.bump_transcript();
        }
    }

    pub(crate) fn update_usage_summary(&mut self, update: &serde_json::Value) {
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
                parts.push(t!(app::USAGE_CTX_RATIO, used = used, size = size).into_owned());
            }
            (Some(used), None) => parts.push(t!(app::USAGE_CTX, used = used).into_owned()),
            _ => {}
        }
        if let Some(cost) = cost {
            parts.push(cost);
        }
        if !parts.is_empty() {
            self.notifications.usage_summary = parts.join("  ");
        }
    }
}
