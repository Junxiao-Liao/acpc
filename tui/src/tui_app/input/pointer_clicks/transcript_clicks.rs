use crate::strings::app;
use crate::tui_app::clipboard::copy_with_notice;
use crate::tui_app::overlay_state::Overlay;
use crate::tui_app::state::{RenderMetrics, TuiState};

pub(super) fn toggle_streaming_thought(state: &mut TuiState) {
    state.streaming.streaming_thought_expanded = !state.streaming.streaming_thought_expanded;
    state.bump_transcript();
}

pub(super) fn open_worker_inspector(state: &mut TuiState, session_id: &str) {
    if let Some(worker) = state.worker_key_for_session(session_id) {
        state.overlay.overlay = Some(Overlay::WorkerInspector { worker, scroll: 0 });
    }
}

pub(super) fn copy_code_block(state: &mut TuiState, idx: usize, metrics: &RenderMetrics) {
    let Some(code) = metrics.transcript_cache.code_blocks.get(idx) else {
        return;
    };
    copy_with_notice(state, Some(app::COPIED_CODE), code);
}
