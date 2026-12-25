use std::collections::{BTreeMap, VecDeque};

use acpc_protocol::events::SessionEvent;
use acpc_protocol::history::HistoryPage;
use anyhow::ensure;
use rust_i18n::t;

use crate::strings::app;
use crate::tui_app::state::TuiState;
use crate::tui_app::state::pending_approvals::PendingApprovals;

const DISPLAYED_PAGE_LIMIT: usize = 4;

struct ShownError {
    after_seq: i64,
    message: String,
}

#[derive(Default)]
pub(crate) struct SessionHistoryView {
    pages: VecDeque<HistoryPage>,
    live_events: BTreeMap<i64, SessionEvent>,
    errors: Vec<ShownError>,
    pub loading_older: bool,
    pub truncated_newer: bool,
}

impl SessionHistoryView {
    pub(crate) fn clear(&mut self) {
        self.pages.clear();
        self.live_events.clear();
        self.errors.clear();
        self.loading_older = false;
        self.truncated_newer = false;
    }

    pub(crate) fn replace_latest(&mut self, page: HistoryPage) {
        self.pages.clear();
        self.live_events.clear();
        self.pages.push_back(page);
        self.truncated_newer = false;
    }

    pub(crate) fn prepend_older(&mut self, page: HistoryPage) -> anyhow::Result<()> {
        let Some(oldest) = self.pages.front() else {
            self.replace_latest(page);
            return Ok(());
        };
        ensure!(
            page.head + 1 == oldest.floor,
            "{}",
            t!(app::HISTORY_NOT_CONTIGUOUS)
        );
        while self.pages.len() >= DISPLAYED_PAGE_LIMIT {
            self.pages.pop_back();
            self.truncated_newer = true;
        }
        self.pages.push_front(page);
        Ok(())
    }

    pub(crate) fn can_load_older(&self) -> bool {
        !self.loading_older && self.pages.front().is_some_and(|page| page.floor > 1)
    }

    pub(crate) fn oldest_floor(&self) -> Option<i64> {
        self.pages.front().map(|page| page.floor)
    }

    pub(crate) fn remember_live(&mut self, event: &SessionEvent) {
        self.live_events.insert(event.seq, event.clone());
    }

    pub(crate) fn remember_error(&mut self, after_seq: i64, message: &str) {
        self.errors.push(ShownError {
            after_seq,
            message: message.to_owned(),
        });
    }

    pub(crate) fn events(&self) -> Vec<SessionEvent> {
        let mut by_seq = BTreeMap::new();
        if let Some(oldest) = self.pages.front() {
            for event in &oldest.state {
                by_seq.insert(event.seq, event.clone());
            }
        }
        for page in &self.pages {
            for event in &page.events {
                by_seq.insert(event.seq, event.clone());
            }
        }
        for (seq, event) in &self.live_events {
            by_seq.insert(*seq, event.clone());
        }
        by_seq.into_values().collect()
    }
}

pub(crate) fn apply_latest_page(state: &mut TuiState, page: HistoryPage) {
    state.session.session_history.replace_latest(page);
    rebuild_history_projection(state);
}

pub(crate) fn prepend_older_page(state: &mut TuiState, page: HistoryPage) -> anyhow::Result<()> {
    state.session.session_history.prepend_older(page)?;
    rebuild_history_projection(state);
    Ok(())
}

pub(crate) fn rebuild_history_projection(state: &mut TuiState) {
    let live = state.session.session_connected;
    let workers = state.streaming.workers.clone();
    let usage_summary = state.notifications.usage_summary.clone();
    let events = state.session.session_history.events();
    let max_seq = events.iter().map(|event| event.seq).max().unwrap_or(0);
    let mut projection = TuiState::new(state.session.local_cwd.clone());
    projection.session.harness = state.session.harness.clone();
    let mut errors = state.session.session_history.errors.iter().peekable();
    for event in events {
        while let Some(error) = errors.next_if(|error| error.after_seq < event.seq) {
            projection.push_error(&error.message);
        }
        projection.apply_historical_event(&event);
    }
    for error in errors {
        projection.push_error(&error.message);
    }
    for node in projection.streaming.workers.values_mut() {
        if !node.status.terminal() {
            node.status = crate::worker_status::WorkerStatus::Failed;
            node.stop_reason = Some("interrupted".to_owned());
            node.current_tool.clear();
        }
    }
    for (turn_id, run) in &mut projection.streaming.research_runs {
        let shown = state.streaming.research_runs.get(turn_id);
        run.started_at = shown.and_then(|shown| shown.started_at);
    }
    state.streaming.research_runs = projection.streaming.research_runs;
    state.streaming.transcript = projection.streaming.transcript;
    state.streaming.expanded_transcript_folds.clear();
    state.streaming.focused_transcript_item = None;
    state.streaming.streaming_assistant = projection.streaming.streaming_assistant;
    state.streaming.streaming_thought = projection.streaming.streaming_thought;
    state.streaming.streaming_message_id = projection.streaming.streaming_message_id;
    state.streaming.message_positions = projection.streaming.message_positions;
    state.streaming.binding_start_index = projection.streaming.binding_start_index;
    state.streaming.workers = projection.streaming.workers;
    state.notifications.usage_summary = projection.notifications.usage_summary;
    if live {
        state.streaming.workers = workers;
        state.notifications.usage_summary = usage_summary;
    }
    state.session.last_seq = state.session.last_seq.max(max_seq);
    state.bump_transcript();
}

pub(crate) fn clear_to_disconnected_draft(state: &mut TuiState) {
    state.session.logical_session_id = None;
    state.streaming.transcript.clear();
    state.streaming.research_runs.clear();
    state.streaming.expanded_transcript_folds.clear();
    state.streaming.focused_transcript_item = None;
    state.streaming.streaming_assistant.clear();
    state.streaming.streaming_thought.clear();
    state.clear_worker_tree();
    state.notifications.usage_summary.clear();
    state.session.active_turn = None;
    state.session.turn_started_at = None;
    state.session.cancelling_turn = false;
    state.session.waiting_prompts.clear();
    state.overlay.approvals = PendingApprovals::default();
    state.overlay.pending_forms.clear();
    state.scroll_transcript_bottom();
    state.viewport.drag_selection = None;
    state.viewport.screen_selection = None;
    state.session.last_seq = 0;
    state.session.session_connected = false;
    state.session.session_history.clear();
    state.session.queued_launch_prompts.clear();
    state.bump_transcript();
}
