use acpc_protocol::capabilities::SessionConfigChoice;
use acpc_protocol::local_sessions::LocalSessionSummary;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use uuid::Uuid;

use crate::tui_app::input::{UiAction, delete_confirmation_answer};
use crate::tui_app::overlay_state::{
    matching_sessions, session_at_row, session_display_title, session_summary_at_row,
    suggested_session_row,
};
use crate::tui_app::text_input::TextInput;

pub(super) struct SessionPicker<'a> {
    pub sessions: &'a [LocalSessionSummary],
    pub selected: &'a mut usize,
    pub scroll: &'a mut usize,
    pub query: &'a mut TextInput,
    pub pending_delete: &'a mut Option<(Uuid, String)>,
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
    open_session: Option<Uuid>,
    key: KeyEvent,
) -> UiAction {
    if let Some((id, _)) = picker.pending_delete.clone() {
        if let Some(confirmed) = delete_confirmation_answer(key.code) {
            *picker.pending_delete = None;
            if confirmed {
                return UiAction::DeleteSession(id);
            }
        }
        return UiAction::None;
    }
    let deletes_selected = (key.modifiers.contains(KeyModifiers::CONTROL)
        && key.code == KeyCode::Char('d'))
        || (key.code == KeyCode::Delete && picker.query.is_empty());
    if deletes_selected {
        if let Some(item) =
            session_summary_at_row(picker.sessions, picker.query.value(), *picker.selected)
        {
            *picker.pending_delete = Some((item.id, session_display_title(item)));
        }
        return UiAction::None;
    }
    let visible = matching_sessions(picker.sessions, picker.query.value()).count() + 1;
    let moves_filter_cursor =
        matches!(key.code, KeyCode::Home | KeyCode::End) && !picker.query.is_empty();
    if !moves_filter_cursor
        && move_list_selection(picker.selected, picker.scroll, key.code, visible)
    {
        return UiAction::None;
    }
    if key.code == KeyCode::Enter {
        return open_selected_session(picker);
    }
    if picker.query.handle_key(key) {
        *picker.selected =
            suggested_session_row(picker.sessions, picker.query.value(), open_session);
        *picker.scroll = 0;
    }
    UiAction::None
}

fn open_selected_session(picker: &SessionPicker<'_>) -> UiAction {
    if *picker.selected == 0 {
        return UiAction::NewSession;
    }
    session_at_row(picker.sessions, picker.query.value(), *picker.selected)
        .map_or(UiAction::None, UiAction::ResumeSession)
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
