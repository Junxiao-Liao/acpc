use acpc_core::workspace_files::WorkspaceFileMatch;
use crossterm::event::{KeyCode, KeyEvent};

use crate::tui_app::file_completion::{
    AtToken, matching_files, reading_file_names, searches_only_some_files,
};
use crate::tui_app::input::UiAction;
use crate::tui_app::input::completion_popup::{
    choose_slash_match, current_file_token, current_slash_matches, fill_slash_match,
    insert_file_completion, step_popup_selection,
};
use crate::tui_app::state::TuiState;

pub(super) fn handle_slash_popup_key(state: &mut TuiState, key: KeyEvent) -> Option<UiAction> {
    let matches = current_slash_matches(state);
    let last = matches.len().checked_sub(1)?;
    let selected = state.composer.slash_selected.min(last);
    state.composer.slash_selected = selected;
    match key.code {
        KeyCode::Up => {
            state.composer.slash_selected = step_popup_selection(selected, matches.len(), -1);
            Some(UiAction::None)
        }
        KeyCode::Down => {
            state.composer.slash_selected = step_popup_selection(selected, matches.len(), 1);
            Some(UiAction::None)
        }
        KeyCode::Esc => {
            state.composer.slash_popup_dismissed = Some(state.composer.editor.text().to_owned());
            Some(UiAction::None)
        }
        KeyCode::Enter if key.modifiers.is_empty() => matches
            .get(selected)
            .map(|chosen| choose_slash_match(state, chosen)),
        KeyCode::Tab if key.modifiers.is_empty() => matches.get(selected).map(|chosen| {
            fill_slash_match(state, chosen);
            UiAction::None
        }),
        _ => None,
    }
}

pub(super) fn handle_file_popup_key(state: &mut TuiState, key: KeyEvent) -> Option<UiAction> {
    let Some(token) = current_file_token(state) else {
        state.composer.file_popup_dismissed = None;
        state.composer.file_popup_selected = 0;
        return None;
    };
    let dismissed_token = state.composer.file_popup_dismissed.as_ref();
    if dismissed_token.is_some_and(|(start, query)| *start == token.start && *query == token.query)
    {
        return None;
    }
    state.composer.file_popup_dismissed = None;
    let candidates = matching_files(&state.composer, &token.query).to_vec();
    if candidates.is_empty() {
        return handle_empty_file_popup_key(state, key, token);
    }
    handle_file_candidates_key(state, key, token, &candidates)
}

fn handle_empty_file_popup_key(
    state: &mut TuiState,
    key: KeyEvent,
    token: AtToken,
) -> Option<UiAction> {
    let reading = reading_file_names(&state.composer);
    match key.code {
        KeyCode::Esc if reading || searches_only_some_files(&state.composer) => {
            state.composer.file_popup_dismissed = Some((token.start, token.query));
            Some(UiAction::None)
        }
        KeyCode::Enter | KeyCode::Tab if reading && key.modifiers.is_empty() => {
            Some(UiAction::None)
        }
        _ => None,
    }
}

fn handle_file_candidates_key(
    state: &mut TuiState,
    key: KeyEvent,
    token: AtToken,
    candidates: &[WorkspaceFileMatch],
) -> Option<UiAction> {
    let count = candidates.len();
    let selected = state
        .composer
        .file_popup_selected
        .min(count.saturating_sub(1));
    state.composer.file_popup_selected = selected;
    match key.code {
        KeyCode::Up => {
            state.composer.file_popup_selected = step_popup_selection(selected, count, -1);
        }
        KeyCode::Down => {
            state.composer.file_popup_selected = step_popup_selection(selected, count, 1);
        }
        KeyCode::Esc => {
            state.composer.file_popup_dismissed = Some((token.start, token.query));
        }
        KeyCode::Enter | KeyCode::Tab if key.modifiers.is_empty() => {
            if let Some(candidate) = candidates.get(selected) {
                insert_file_completion(state, &candidate.path);
            }
        }
        _ => return None,
    }
    Some(UiAction::None)
}
