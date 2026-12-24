use crossterm::event::{KeyCode, KeyEvent};

use crate::tui_app::input::UiAction;
use crate::tui_app::overlay_state::Overlay;
use crate::tui_app::state::{TuiState, WorkersFocus};

pub(super) fn handle_tool_card_key(state: &mut TuiState, key: KeyEvent) -> Option<UiAction> {
    let call_id = state.streaming.focused_tool_card.clone()?;
    match key.code {
        KeyCode::Enter => {
            if !state.streaming.expanded_tool_cards.remove(&call_id) {
                state.streaming.expanded_tool_cards.insert(call_id);
            }
            state.bump_transcript();
            Some(UiAction::None)
        }
        KeyCode::Esc => {
            unfocus_tool_card(state);
            Some(UiAction::None)
        }
        KeyCode::Char(_) | KeyCode::Backspace | KeyCode::Delete => {
            unfocus_tool_card(state);
            None
        }
        _ => None,
    }
}

fn unfocus_tool_card(state: &mut TuiState) {
    state.streaming.focused_tool_card = None;
    state.bump_transcript();
}

pub(super) fn handle_workers_key(state: &mut TuiState, key: KeyEvent) -> Option<UiAction> {
    match state.streaming.workers_focus {
        WorkersFocus::None => None,
        WorkersFocus::Badge => handle_workers_badge_key(state, key),
        WorkersFocus::List => handle_workers_list_key(state, key),
    }
}

fn handle_workers_badge_key(state: &mut TuiState, key: KeyEvent) -> Option<UiAction> {
    match key.code {
        KeyCode::Up | KeyCode::Esc => state.unfocus_workers(),
        KeyCode::Enter | KeyCode::Down => state.focus_workers_list(),
        KeyCode::Char(_) | KeyCode::Backspace | KeyCode::Delete => {
            state.unfocus_workers();
            return None;
        }
        _ => {}
    }
    Some(UiAction::None)
}

fn handle_workers_list_key(state: &mut TuiState, key: KeyEvent) -> Option<UiAction> {
    match key.code {
        KeyCode::Up => state.move_worker_selection(-1),
        KeyCode::Down => state.move_worker_selection(1),
        KeyCode::PageUp => state.move_worker_selection(-5),
        KeyCode::PageDown => state.move_worker_selection(5),
        KeyCode::Home => state.move_worker_selection(isize::MIN / 2),
        KeyCode::End => state.move_worker_selection(isize::MAX / 2),
        KeyCode::Enter => {
            if let Some(worker) = state.selected_worker_key() {
                state.overlay.overlay = Some(Overlay::WorkerInspector { worker, scroll: 0 });
            }
        }
        KeyCode::Esc => state.unfocus_workers(),
        KeyCode::Char(_) | KeyCode::Backspace | KeyCode::Delete => {
            state.unfocus_workers();
            return None;
        }
        _ => {}
    }
    Some(UiAction::None)
}
