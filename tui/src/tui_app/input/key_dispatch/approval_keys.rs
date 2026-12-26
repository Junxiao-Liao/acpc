use acpc_protocol::approvals::PermissionDecision;
use crossterm::event::{KeyCode, KeyEvent};

use crate::tui_app::input::UiAction;
use crate::tui_app::input::core::{
    approval_fits_its_card, scroll_approval_by, scroll_approval_page,
};
use crate::tui_app::render_approval::approval_choices;
use crate::tui_app::state::{RenderMetrics, TuiState};

pub(super) fn handle_approval_key(
    state: &mut TuiState,
    key: KeyEvent,
    metrics: &RenderMetrics,
) -> Option<UiAction> {
    let belongs_to_card = key.modifiers.is_empty()
        && matches!(
            key.code,
            KeyCode::Enter
                | KeyCode::Esc
                | KeyCode::Up
                | KeyCode::Down
                | KeyCode::Left
                | KeyCode::Right
                | KeyCode::PageUp
                | KeyCode::PageDown
                | KeyCode::Home
                | KeyCode::End
        );
    if !belongs_to_card || !state.approval_has_focus() {
        return None;
    }
    let answers = matches!(key.code, KeyCode::Enter | KeyCode::Esc);
    if answers && state.overlay.approvals.answers_delayed() {
        state.overlay.approvals.delay_answers();
        return Some(UiAction::None);
    }
    let card = state.overlay.approvals.current()?;
    let decision_id = card.decision_id;
    let choices = approval_choices(card);
    let last_choice = choices.len().saturating_sub(1);
    let selected = state.overlay.approvals.selected.min(last_choice);
    let turns_pages = matches!(
        key.code,
        KeyCode::PageUp | KeyCode::PageDown | KeyCode::Home | KeyCode::End
    );
    if turns_pages && approval_fits_its_card(state, metrics) {
        return None;
    }
    match key.code {
        KeyCode::Up => scroll_approval_by(state, metrics, -1),
        KeyCode::Down => scroll_approval_by(state, metrics, 1),
        KeyCode::PageUp => scroll_approval_page(state, metrics, -1),
        KeyCode::PageDown => scroll_approval_page(state, metrics, 1),
        KeyCode::Home => scroll_approval_by(state, metrics, isize::MIN),
        KeyCode::End => scroll_approval_by(state, metrics, isize::MAX),
        KeyCode::Left => state.overlay.approvals.selected = selected.saturating_sub(1),
        KeyCode::Right => state.overlay.approvals.selected = (selected + 1).min(last_choice),
        KeyCode::Esc => {
            return Some(UiAction::ResolvePermission(
                decision_id,
                PermissionDecision::Cancel,
            ));
        }
        _ => {
            return choices
                .get(selected)
                .map(|decision| UiAction::ResolvePermission(decision_id, *decision));
        }
    }
    Some(UiAction::None)
}
