use crate::strings::app;
use crate::tui_app::clipboard::copy_with_notice;
use crate::tui_app::input::pointer_folds::toggle_transcript_item;
use crate::tui_app::overlay_state::Overlay;
use crate::tui_app::state::{FocusedTranscriptItem, RenderMetrics, TuiState};

pub(super) fn toggle_clicked_item(state: &mut TuiState, item: FocusedTranscriptItem) {
    toggle_transcript_item(state, &item);
    match &mut state.overlay.overlay {
        Some(Overlay::WorkerInspector { focused, .. }) => *focused = Some(item),
        _ => {
            state.unfocus_workers();
            state.streaming.focused_transcript_item = Some(item);
        }
    }
}

pub(crate) fn open_worker_inspector(state: &mut TuiState, session_id: &str) {
    if let Some(worker) = state.worker_key_for_session(session_id) {
        state.overlay.overlay = Some(Overlay::worker_inspector(worker));
    }
}

pub(super) fn copy_code_block(state: &mut TuiState, idx: usize, metrics: &RenderMetrics) {
    let Some(code) = metrics.transcript_cache.code_blocks.get(idx) else {
        return;
    };
    copy_with_notice(state, Some(app::COPIED_CODE), code);
}
