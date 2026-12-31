use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;

use acpc_protocol::events::SessionEvent;
use acpc_protocol::history::HistoryPage;
use anyhow::ensure;
use rust_i18n::t;

use crate::strings::app;
use crate::tui_app::board_state::add_boards_of_history;
use crate::tui_app::state::pending_approvals::PendingApprovals;
use crate::tui_app::state::{TuiState, Usage};

struct ShownError {
    after_seq: i64,
    message: String,
}

#[derive(Default)]
pub(crate) struct SessionHistoryView {
    pages: VecDeque<Arc<HistoryPage>>,
    live_events: BTreeMap<i64, SessionEvent>,
    errors: Vec<ShownError>,
    pub loading_older: bool,
}

impl SessionHistoryView {
    pub(crate) fn clear(&mut self) {
        self.pages.clear();
        self.live_events.clear();
        self.errors.clear();
        self.loading_older = false;
    }

    pub(crate) fn replace_latest(&mut self, page: Arc<HistoryPage>) {
        self.pages.clear();
        self.live_events.clear();
        self.pages.push_back(page);
    }

    pub(crate) fn prepend_older(&mut self, page: Arc<HistoryPage>) -> anyhow::Result<()> {
        let Some(oldest) = self.pages.front() else {
            self.replace_latest(page);
            return Ok(());
        };
        ensure!(
            page.head + 1 == oldest.floor,
            "{}",
            t!(app::HISTORY_NOT_CONTIGUOUS)
        );
        self.pages.push_front(page);
        Ok(())
    }

    pub(crate) fn can_load_older(&self) -> bool {
        !self.loading_older && self.pages.front().is_some_and(|page| page.floor > 1)
    }

    pub(crate) fn oldest_floor(&self) -> Option<i64> {
        self.pages.front().map(|page| page.floor)
    }

    fn newest_seq(&self) -> i64 {
        let read = self.pages.back().map(|page| page.head);
        let live = self.live_events.last_key_value().map(|(seq, _)| *seq);
        read.max(live).unwrap_or(0)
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

pub(crate) fn apply_latest_page(state: &mut TuiState, page: Arc<HistoryPage>) {
    state.session.session_history.replace_latest(page);
    rebuild_history_projection(state);
}

pub(crate) fn prepend_older_page(state: &mut TuiState, page: HistoryPage) -> anyhow::Result<()> {
    state
        .session
        .session_history
        .prepend_older(Arc::new(page))?;
    rebuild_history_projection(state);
    Ok(())
}

pub(crate) fn rebuild_history_projection(state: &mut TuiState) {
    let live = state.session.session_connected;
    let rows_before = state.streaming.transcript.len();
    let usage = state.notifications.usage.clone();
    let events = state.session.session_history.events();
    let mut projection = TuiState::new(state.session.local_cwd.clone());
    projection.streaming.image_files = state.streaming.image_files.clone();
    projection
        .session
        .harness
        .clone_from(&state.session.harness);
    projection.session.logical_session_id = state.session.logical_session_id;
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
    for (key, node) in &mut projection.streaming.workers {
        if live {
            let shown = state.streaming.workers.get(key);
            node.started_at = shown.and_then(|shown| shown.started_at);
            node.finished_at = shown.and_then(|shown| shown.finished_at);
        } else if !node.status.terminal() {
            node.status = crate::worker_status::WorkerStatus::Failed;
            node.stop_reason = Some("interrupted".to_owned());
            node.stop_running_tools();
        }
    }
    for (turn_id, run) in &mut projection.streaming.research_runs {
        let shown = state.streaming.research_runs.get(turn_id);
        run.started_at = shown.and_then(|shown| shown.started_at);
    }
    state.streaming.research_runs = projection.streaming.research_runs;
    state.streaming.transcript = projection.streaming.transcript;
    let rows_added = state.streaming.transcript.len() as isize - rows_before as isize;
    state.move_opened_rows(|row| row.checked_add_signed(rows_added));
    state.streaming.streaming_assistant = projection.streaming.streaming_assistant;
    state.streaming.streaming_thought = projection.streaming.streaming_thought;
    state.streaming.streaming_message_id = projection.streaming.streaming_message_id;
    state.streaming.message_positions = projection.streaming.message_positions;
    state.streaming.binding_start_index = projection.streaming.binding_start_index;
    state.streaming.workers = projection.streaming.workers;
    add_boards_of_history(state, projection.streaming.boards);
    state.notifications.usage = projection.notifications.usage;
    if live {
        state.notifications.usage = usage;
    }
    state.session.last_seq = state
        .session
        .last_seq
        .max(state.session.session_history.newest_seq());
    state.bump_transcript();
}

pub(crate) fn clear_to_disconnected_draft(state: &mut TuiState) {
    state.session.logical_session_id = None;
    state.session.branch_point = None;
    state.streaming.transcript.clear();
    state.streaming.research_runs.clear();
    state.streaming.expanded_transcript_folds.clear();
    state.streaming.focused_transcript_item = None;
    state.streaming.streaming_assistant.clear();
    state.streaming.streaming_thought.clear();
    state.clear_worker_tree();
    state.notifications.usage = Usage::default();
    state.session.active_turn = None;
    state.session.turn_started_at = None;
    state.session.mode_change = None;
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
    state.bump_transcript();
}
