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
    if key.code == KeyCode::Enter {
        return submit_form(form, state);
    }
    let len = form.fields.len();
    if len == 0 {
        return UiAction::None;
    }
    match key.code {
        KeyCode::Up => form.selected = (form.selected + len - 1) % len,
        KeyCode::Down => form.selected = (form.selected + 1) % len,
        _ => {
            if let Some(field) = form.fields.get_mut(form.selected) {
                edit_field(&mut field.kind, key);
            }
        }
    }
    UiAction::None
}

fn edit_field(kind: &mut FormFieldKind, key: KeyEvent) {
    match key.code {
        KeyCode::Left => step_field_value(kind, key, |index, count| (index + count - 1) % count),
        KeyCode::Right => step_field_value(kind, key, |index, count| (index + 1) % count),
        KeyCode::Char(' ') => toggle_field_value(kind, key),
        KeyCode::Backspace | KeyCode::Delete | KeyCode::Home | KeyCode::End => {
            if let FormFieldKind::Text(text) | FormFieldKind::Number { text, .. } = kind {
                text.handle_key(key);
            }
        }
        KeyCode::Char(ch) => type_character(kind, key, ch),
        _ => {}
    }
}

fn step_field_value(
    kind: &mut FormFieldKind,
    key: KeyEvent,
    step: impl FnOnce(usize, usize) -> usize,
) {
    match kind {
        FormFieldKind::Boolean(value) => *value = !*value,
        FormFieldKind::Enum { options, selected } => {
            if !options.is_empty() {
                *selected = step(*selected, options.len());
            }
        }
        FormFieldKind::MultiSelect {
            options, cursor, ..
        } => {
            if !options.is_empty() {
                *cursor = step(*cursor, options.len());
            }
        }
        FormFieldKind::Text(text) | FormFieldKind::Number { text, .. } => {
            text.handle_key(key);
        }
    }
}

fn toggle_field_value(kind: &mut FormFieldKind, key: KeyEvent) {
    match kind {
        FormFieldKind::Boolean(value) => *value = !*value,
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
        FormFieldKind::Enum { .. } => {}
    }
}

fn type_character(kind: &mut FormFieldKind, key: KeyEvent, ch: char) {
    let is_chord = key
        .modifiers
        .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT);
    match kind {
        FormFieldKind::Text(text) => {
            text.handle_key(key);
        }
        FormFieldKind::Number { text, .. }
            if is_chord || ch.is_ascii_digit() || matches!(ch, '.' | '-' | '+' | 'e' | 'E') =>
        {
            text.handle_key(key);
        }
        _ => {}
    }
}
