use acpc_protocol::capabilities::SessionConfigChoice;
use acpc_protocol::local_sessions::LocalSessionSummary;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::tui_app::input::UiAction;
use crate::tui_app::overlay_state::session_matches;
use crate::tui_app::text_input::TextInput;

pub(super) struct SessionPicker<'a> {
    pub sessions: &'a [LocalSessionSummary],
    pub selected: &'a mut usize,
    pub scroll: &'a mut usize,
    pub query: &'a mut TextInput,
}

pub(super) fn handle_mode_picker_key(
    modes: &[SessionConfigChoice],
    selected: &mut usize,
    scroll: &mut usize,
    key: KeyEvent,
    keep_overlay: &mut bool,
) -> UiAction {
    if move_list_selection(selected, scroll, key.code, modes.len()) {
        return UiAction::None;
    }
    let cycles_mode = key.code == KeyCode::BackTab
        || (key.code == KeyCode::Tab && key.modifiers.contains(KeyModifiers::SHIFT));
    if cycles_mode {
        *keep_overlay = false;
        return UiAction::CycleMode;
    }
    if key.code == KeyCode::Enter
        && let Some(choice) = modes.get(*selected)
    {
        *keep_overlay = false;
        return UiAction::SetMode(choice.value.clone());
    }
    UiAction::None
}

pub(super) fn handle_sessions_key(
    picker: &mut SessionPicker<'_>,
    key: KeyEvent,
    keep_overlay: &mut bool,
) -> UiAction {
    let visible = picker
        .sessions
        .iter()
        .filter(|item| session_matches(item, picker.query.value()))
        .count()
        + 1;
    let moves_filter_cursor =
        matches!(key.code, KeyCode::Home | KeyCode::End) && !picker.query.is_empty();
    if !moves_filter_cursor
        && move_list_selection(picker.selected, picker.scroll, key.code, visible)
    {
        return UiAction::None;
    }
    if key.code == KeyCode::Enter {
        return open_selected_session(picker, keep_overlay);
    }
    if picker.query.handle_key(key) {
        *picker.selected = 0;
        *picker.scroll = 0;
    }
    UiAction::None
}

fn open_selected_session(picker: &SessionPicker<'_>, keep_overlay: &mut bool) -> UiAction {
    let Some(session_index) = picker.selected.checked_sub(1) else {
        *keep_overlay = false;
        return UiAction::NewSession;
    };
    let chosen = picker
        .sessions
        .iter()
        .filter(|item| session_matches(item, picker.query.value()))
        .nth(session_index);
    chosen.map_or(UiAction::None, |item| {
        *keep_overlay = false;
        UiAction::ResumeSession(item.id)
    })
}

fn move_list_selection(
    selected: &mut usize,
    scroll: &mut usize,
    code: KeyCode,
    count: usize,
) -> bool {
    let last = count.saturating_sub(1);
    match code {
        KeyCode::Up => {
            *selected = selected.saturating_sub(1);
            *scroll = (*scroll).min(*selected);
        }
        KeyCode::Down => {
            if *selected < last {
                *selected += 1;
            }
        }
        KeyCode::PageUp => {
            *selected = selected.saturating_sub(8);
            *scroll = (*scroll).min(*selected);
        }
        KeyCode::PageDown => *selected = selected.saturating_add(8).min(last),
        KeyCode::Home => {
            *selected = 0;
            *scroll = 0;
        }
        KeyCode::End => *selected = last,
        _ => return false,
    }
    true
}
