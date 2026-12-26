use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::tui_app::input::pointer_folds::toggle_transcript_item;
use crate::tui_app::line_focus::FocusStep;
use crate::tui_app::state::{FocusedTranscriptItem, RenderMetrics, TuiState};

pub(crate) fn handle_worker_inspector_key(
    state: &mut TuiState,
    scroll: &mut usize,
    focused: &mut Option<FocusedTranscriptItem>,
    key: KeyEvent,
    metrics: &RenderMetrics,
) {
    if key.modifiers.contains(KeyModifiers::CONTROL) {
        if key.code == KeyCode::Char('o') {
            state.toggle_transcript_detail();
        }
        return;
    }
    let Some(shown) = metrics
        .inspected_worker
        .as_ref()
        .map(|worker| worker.shown_lines(*scroll))
    else {
        return;
    };
    *scroll = shown.top;
    if let Some(step) = FocusStep::of_key(key.code) {
        if let Some(moved) = shown.after_step(focused.as_ref(), step) {
            *scroll = moved.top;
            *focused = moved.focused;
        }
    } else if let (KeyCode::Enter, Some(item)) = (key.code, focused) {
        *scroll = shown.top_with(item);
        toggle_transcript_item(state, item);
    }
}
