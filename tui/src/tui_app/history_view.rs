use std::collections::{BTreeMap, VecDeque};

use acpc_protocol::events::SessionEvent;
use acpc_protocol::history::HistoryPage;
use anyhow::ensure;

use crate::tui_app::state::TuiState;

const DISPLAYED_PAGE_LIMIT: usize = 4;

#[derive(Default)]
pub struct SessionHistoryView {
    pages: VecDeque<HistoryPage>,
    live_events: BTreeMap<i64, SessionEvent>,
    pub loading_older: bool,
    pub truncated_newer: bool,
}

impl SessionHistoryView {
    pub fn clear(&mut self) {
        self.pages.clear();
        self.live_events.clear();
        self.loading_older = false;
        self.truncated_newer = false;
    }

    pub fn replace_latest(&mut self, page: HistoryPage) {
        self.pages.clear();
        self.live_events.clear();
        self.pages.push_back(page);
        self.truncated_newer = false;
    }

    pub fn prepend_older(&mut self, page: HistoryPage) -> anyhow::Result<()> {
        let Some(oldest) = self.pages.front() else {
            self.replace_latest(page);
            return Ok(());
        };
        ensure!(
            page.head + 1 == oldest.floor,
            "older history page is not contiguous"
        );
        while self.pages.len() >= DISPLAYED_PAGE_LIMIT {
            self.pages.pop_back();
            self.truncated_newer = true;
        }
        self.pages.push_front(page);
        Ok(())
    }

    pub fn can_load_older(&self) -> bool {
        !self.loading_older && self.pages.front().is_some_and(|page| page.floor > 1)
    }

    pub fn oldest_floor(&self) -> Option<i64> {
        self.pages.front().map(|page| page.floor)
    }

    pub fn remember_live(&mut self, event: &SessionEvent) {
        self.live_events.insert(event.seq, event.clone());
    }

    pub fn events(&self) -> Vec<SessionEvent> {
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

pub fn apply_latest_page(state: &mut TuiState, page: HistoryPage) {
    state.session_history.replace_latest(page);
    rebuild_history_projection(state);
}

pub fn prepend_older_page(state: &mut TuiState, page: HistoryPage) -> anyhow::Result<()> {
    state.session_history.prepend_older(page)?;
    rebuild_history_projection(state);
    Ok(())
}

pub fn rebuild_history_projection(state: &mut TuiState) {
    let live = state.session_connected;
    let workers = state.workers.clone();
    let usage_summary = state.usage_summary.clone();
    let show_workers_pane = state.show_workers_pane;
    let events = state.session_history.events();
    let max_seq = events.iter().map(|event| event.seq).max().unwrap_or(0);
    let mut projection = TuiState::new(state.local_cwd.clone());
    projection.harness = state.harness.clone();
    for event in events {
        projection.apply_historical_event(&event);
    }
    for node in projection.workers.values_mut() {
        if !node.status.terminal() {
            node.status = crate::tui_app::worker_tree::WorkerStatus::Failed;
            node.stop_reason = Some("interrupted".to_owned());
            node.current_tool.clear();
        }
    }
    projection.show_workers_pane = state.orchestration.is_some();
    state.transcript = projection.transcript;
    state.expanded_transcript_folds.clear();
    state.streaming_assistant = projection.streaming_assistant;
    state.streaming_thought = projection.streaming_thought;
    state.streaming_message_id = projection.streaming_message_id;
    state.message_positions = projection.message_positions;
    state.binding_start_index = projection.binding_start_index;
    state.workers = projection.workers;
    state.usage_summary = projection.usage_summary;
    state.show_workers_pane = projection.show_workers_pane;
    if live {
        state.workers = workers;
        state.usage_summary = usage_summary;
        state.show_workers_pane = show_workers_pane;
    }
    state.last_seq = state.last_seq.max(max_seq);
    state.bump_transcript();
}

pub fn clear_to_disconnected_draft(state: &mut TuiState) {
    state.logical_session_id = None;
    state.transcript.clear();
    state.expanded_transcript_folds.clear();
    state.streaming_assistant.clear();
    state.streaming_thought.clear();
    state.clear_worker_tree();
    state.usage_summary.clear();
    state.active_turn = None;
    state.turn_started_at = None;
    state.queued_count = 0;
    state.pending_permissions.clear();
    state.approval_selected = 0;
    state.approval_shown_at = None;
    state.pending_forms.clear();
    state.scroll_transcript_bottom();
    state.drag_selection = None;
    state.screen_selection = None;
    state.last_seq = 0;
    state.session_connected = false;
    state.session_history.clear();
    state.queued_launch_prompts.clear();
    state.bump_transcript();
}
