use acpc_core::workspace_files::WorkspaceFileMatch;

use super::core::UiAction;
use crate::tui_app::commands::{SlashMatch, visible_slash_matches};
use crate::tui_app::composer_commands::dispatch_slash_selection;
use crate::tui_app::file_completion::{
    AtToken, accept_completion, at_token_at_cursor, match_files,
};
use crate::tui_app::state::TuiState;

const FILE_COMPLETION_LIMIT: usize = 8;

pub(super) fn current_slash_matches(state: &TuiState) -> Vec<SlashMatch> {
    visible_slash_matches(
        state.composer.editor.text(),
        &state.session.controls,
        &state.session.harness,
        state.composer.slash_popup_dismissed.as_deref(),
    )
}

pub(super) fn choose_slash_match(state: &mut TuiState, chosen: &SlashMatch) -> UiAction {
    if chosen.fills_on_enter() {
        fill_slash_match(state, chosen);
        return UiAction::None;
    }
    state.composer.editor.clear();
    state.composer.slash_selected = 0;
    state.composer.slash_popup_dismissed = None;
    dispatch_slash_selection(state, chosen)
}

pub(super) fn fill_slash_match(state: &mut TuiState, chosen: &SlashMatch) {
    state.composer.editor.set_text(chosen.insert_text());
    state.composer.slash_selected = 0;
    state.composer.slash_popup_dismissed = None;
}

pub(super) fn current_file_token(state: &TuiState) -> Option<AtToken> {
    at_token_at_cursor(state.composer.editor.text(), state.composer.editor.cursor())
}

pub(super) fn matching_files(state: &TuiState, query: &str) -> Vec<WorkspaceFileMatch> {
    state
        .composer
        .file_index
        .as_ref()
        .map_or_default(|index| match_files(query, index, FILE_COMPLETION_LIMIT))
}

pub(super) fn insert_file_completion(state: &mut TuiState, path: &str) {
    if let Some((text, cursor)) = accept_completion(
        state.composer.editor.text(),
        state.composer.editor.cursor(),
        path,
    ) {
        state.composer.editor.set_text(text);
        state.composer.editor.set_cursor(cursor);
    }
    state.composer.file_popup_selected = 0;
}

pub(super) fn step_popup_selection(selected: usize, count: usize, delta: isize) -> usize {
    if delta < 0 {
        selected.saturating_sub(1)
    } else if selected + 1 < count {
        selected + 1
    } else {
        selected
    }
}
