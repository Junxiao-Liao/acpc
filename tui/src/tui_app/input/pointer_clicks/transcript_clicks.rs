use rust_i18n::t;

use crate::strings::app;
use crate::tui_app::clipboard::copy_text;
use crate::tui_app::input::pointer_folds::toggle_thought_fold;
use crate::tui_app::overlay_state::Overlay;
use crate::tui_app::state::{RenderMetrics, ToastKind, TuiState};

pub(super) fn toggle_transcript_fold(state: &mut TuiState, key: usize) {
    toggle_thought_fold(state, key);
    state.bump_transcript();
}

pub(super) fn toggle_streaming_thought(state: &mut TuiState, key: &str) {
    if !state.streaming.expanded_streaming_thoughts.remove(key) {
        state
            .streaming
            .expanded_streaming_thoughts
            .insert(key.to_owned());
    }
    state.bump_transcript();
}

pub(super) fn toggle_tool_card(state: &mut TuiState, key: &str) {
    if !state.streaming.expanded_tool_cards.remove(key) {
        state.streaming.expanded_tool_cards.insert(key.to_owned());
    }
    state.streaming.focused_tool_card = Some(key.to_owned());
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
    let _ = copy_text(code);
    let lines = code.lines().count().max(1);
    state.set_toast(
        t!(app::COPIED_CODE, lines = lines).into_owned(),
        ToastKind::Success,
    );
}
