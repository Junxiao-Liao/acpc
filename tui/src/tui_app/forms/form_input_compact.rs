use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::form_input::submit_form;
use crate::tui_app::form_state::{FormFieldKind, FormState};
use crate::tui_app::input::UiAction;
use crate::tui_app::state::TuiState;

pub(super) fn handle_compact_fields_key(
    form: &mut FormState,
    state: &mut TuiState,
    key: KeyEvent,
) -> UiAction {
    let len = form.fields.len();
    if len == 0 {
        return if key.code == KeyCode::Enter {
            submit_form(form, state)
        } else {
            UiAction::None
        };
    }
    match key.code {
        KeyCode::Up => {
            form.selected = (form.selected + len - 1) % len;
            UiAction::None
        }
        KeyCode::Down => {
            form.selected = (form.selected + 1) % len;
            UiAction::None
        }
        KeyCode::Left => {
            if let Some(field) = form.fields.get_mut(form.selected) {
                match &mut field.kind {
                    FormFieldKind::Boolean(b) => *b = !*b,
                    FormFieldKind::Enum { options, selected } if !options.is_empty() => {
                        *selected = (*selected + options.len() - 1) % options.len();
                    }
                    FormFieldKind::MultiSelect {
                        options, cursor, ..
                    } if !options.is_empty() => {
                        *cursor = (*cursor + options.len() - 1) % options.len();
                    }
                    FormFieldKind::Text(text) | FormFieldKind::Number { text, .. } => {
                        text.handle_key(key);
                    }
                    _ => {}
                }
            }
            UiAction::None
        }
        KeyCode::Right => {
            if let Some(field) = form.fields.get_mut(form.selected) {
                match &mut field.kind {
                    FormFieldKind::Boolean(b) => *b = !*b,
                    FormFieldKind::Enum { options, selected } if !options.is_empty() => {
                        *selected = (*selected + 1) % options.len();
                    }
                    FormFieldKind::MultiSelect {
                        options, cursor, ..
                    } if !options.is_empty() => {
                        *cursor = (*cursor + 1) % options.len();
                    }
                    FormFieldKind::Text(text) | FormFieldKind::Number { text, .. } => {
                        text.handle_key(key);
                    }
                    _ => {}
                }
            }
            UiAction::None
        }
        KeyCode::Char(' ') => {
            if let Some(field) = form.fields.get_mut(form.selected) {
                match &mut field.kind {
                    FormFieldKind::Boolean(b) => *b = !*b,
                    FormFieldKind::MultiSelect {
                        checked, cursor, ..
                    } => {
                        if let Some(slot) = checked.get_mut(*cursor) {
                            *slot = !*slot;
                        }
                    }
                    FormFieldKind::Text(text) | FormFieldKind::Number { text, .. } => {
                        text.handle_key(key);
                    }
                    _ => {}
                }
            }
            UiAction::None
        }
        KeyCode::Enter => submit_form(form, state),
        KeyCode::Backspace | KeyCode::Delete | KeyCode::Home | KeyCode::End => {
            if let Some(field) = form.fields.get_mut(form.selected) {
                match &mut field.kind {
                    FormFieldKind::Text(text) | FormFieldKind::Number { text, .. } => {
                        text.handle_key(key);
                    }
                    _ => {}
                }
            }
            UiAction::None
        }
        KeyCode::Char(ch) => {
            if let Some(field) = form.fields.get_mut(form.selected) {
                match &mut field.kind {
                    FormFieldKind::Text(text) => {
                        text.handle_key(key);
                    }
                    FormFieldKind::Number { text, .. }
                        if ch.is_ascii_digit()
                            || matches!(ch, '.' | '-' | '+' | 'e' | 'E')
                            || key
                                .modifiers
                                .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
                    {
                        text.handle_key(key);
                    }
                    _ => {}
                }
            }
            UiAction::None
        }
        _ => UiAction::None,
    }
}
