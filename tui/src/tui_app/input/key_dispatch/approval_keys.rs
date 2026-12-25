use acpc_protocol::approvals::{PermissionCard, PermissionDecision};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::tui_app::input::UiAction;
use crate::tui_app::input::core::{
    approval_fits_its_card, scroll_approval_by, scroll_approval_page,
};
use crate::tui_app::input_clipboard::hotkey_to_decision;
use crate::tui_app::render_approval::approval_choices;
use crate::tui_app::state::{RenderMetrics, TuiState, WorkersFocus};

pub(super) fn handle_approval_key(
    state: &mut TuiState,
    key: KeyEvent,
    metrics: &RenderMetrics,
) -> Option<UiAction> {
    let is_typed = matches!(key.code, KeyCode::Char(_));
    let moves_in_workers = state.streaming.workers_focus != WorkersFocus::None && !is_typed;
    if moves_in_workers || !state.composer.editor.is_empty() {
        return None;
    }
    let card = state.overlay.pending_permissions.first().cloned()?;
    if state.approval_in_grace() {
        return Some(UiAction::None);
    }
    match key.code {
        KeyCode::Up => scroll_approval_by(state, metrics, -1),
        KeyCode::Down => scroll_approval_by(state, metrics, 1),
        KeyCode::PageUp | KeyCode::PageDown if approval_fits_its_card(state, metrics) => {
            return None;
        }
        KeyCode::PageUp => scroll_approval_page(state, metrics, -1),
        KeyCode::PageDown => scroll_approval_page(state, metrics, 1),
        KeyCode::Left => {
            state.overlay.approval_selected = state.overlay.approval_selected.saturating_sub(1);
        }
        KeyCode::Right => {
            if state.overlay.approval_selected + 1 < approval_choices(&card).len() {
                state.overlay.approval_selected += 1;
            }
        }
        _ => {
            return approval_decision(&card, state.overlay.approval_selected, key)
                .map(|decision| UiAction::ResolvePermission(card.decision_id, decision));
        }
    }
    Some(UiAction::None)
}

fn approval_decision(
    card: &PermissionCard,
    selected: usize,
    key: KeyEvent,
) -> Option<PermissionDecision> {
    let plain_key = !key
        .modifiers
        .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT);
    match key.code {
        KeyCode::Enter => approval_choices(card)
            .get(selected)
            .map(|(hotkey, _)| hotkey_to_decision(hotkey)),
        KeyCode::Char('y') if plain_key && card.can_approve => Some(PermissionDecision::Approve),
        KeyCode::Char('a') if plain_key && card.can_always_this_session => {
            Some(PermissionDecision::AlwaysThisSession)
        }
        KeyCode::Char('n') if plain_key && card.can_deny => Some(PermissionDecision::Deny),
        KeyCode::Esc => Some(PermissionDecision::Cancel),
        _ => None,
    }
}
