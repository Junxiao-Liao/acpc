mod approval_keys;
mod completion_popup_keys;
mod composer_keys;
mod focused_pane_keys;
mod interrupt_keys;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::core::UiAction;
use crate::tui_app::input_overlays::handle_overlay_key;
use crate::tui_app::state::{RenderMetrics, TuiState};
use approval_keys::handle_approval_key;
use completion_popup_keys::{handle_file_popup_key, handle_slash_popup_key};
use composer_keys::{handle_alt_key, handle_composer_key, handle_control_key};
use focused_pane_keys::{handle_transcript_item_key, handle_workers_key};
use interrupt_keys::handle_interrupt_key;

pub(super) fn handle_key_impl(
    state: &mut TuiState,
    key: KeyEvent,
    metrics: &RenderMetrics,
) -> UiAction {
    if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
        return handle_interrupt_key(state, metrics);
    }
    state.notifications.last_ctrl_c = None;
    if key.code != KeyCode::Esc {
        state.take_tree_escape_offer();
    }
    if state.overlay.overlay.is_some() {
        return handle_overlay_key(state, key, metrics);
    }
    if key.code == KeyCode::Esc && clear_selection(state) {
        return UiAction::None;
    }
    if let Some(action) = handle_approval_key(state, key, metrics) {
        return action;
    }
    state.overlay.approvals.delay_answers();
    let covered_draft = state
        .overlay
        .approvals
        .focused_over_draft
        .then(|| state.composer.editor.text().to_owned());
    let action = handle_main_screen_key(state, key, metrics);
    if covered_draft.is_some_and(|draft| draft != state.composer.editor.text()) {
        state.overlay.approvals.focused_over_draft = false;
    }
    action
}

fn handle_main_screen_key(
    state: &mut TuiState,
    key: KeyEvent,
    metrics: &RenderMetrics,
) -> UiAction {
    if key.modifiers.contains(KeyModifiers::CONTROL) {
        return handle_control_key(state, key);
    }
    if key.modifiers.contains(KeyModifiers::ALT) {
        return handle_alt_key(state, key, metrics);
    }
    handle_transcript_item_key(state, key, metrics)
        .or_else(|| handle_workers_key(state, key, metrics))
        .or_else(|| handle_slash_popup_key(state, key))
        .or_else(|| handle_file_popup_key(state, key))
        .unwrap_or_else(|| handle_composer_key(state, key, metrics))
}

fn clear_selection(state: &mut TuiState) -> bool {
    state.viewport.drag_selection.take().is_some()
        || state.viewport.screen_selection.take().is_some()
}
