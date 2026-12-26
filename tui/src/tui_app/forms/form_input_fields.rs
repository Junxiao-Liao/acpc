use crossterm::event::{KeyCode, KeyEvent};

use super::form_input::edit_number;
use crate::tui_app::form_state::{FieldsForm, FormFieldKind};
use crate::tui_app::question_form::FormAction;

pub(super) fn handle_fields_key(form: &mut FieldsForm, key: KeyEvent) -> Option<FormAction> {
    let count = form.fields.len().max(1);
    match key.code {
        KeyCode::Enter => return Some(FormAction::Submit),
        KeyCode::Up | KeyCode::BackTab => form.selected = (form.selected + count - 1) % count,
        KeyCode::Down | KeyCode::Tab => form.selected = (form.selected + 1) % count,
        _ => {
            if let Some(field) = form.fields.get_mut(form.selected) {
                edit_field(&mut field.kind, key);
            }
        }
    }
    None
}

fn edit_field(kind: &mut FormFieldKind, key: KeyEvent) {
    match kind {
        FormFieldKind::Text(text) => {
            text.handle_key(key);
        }
        FormFieldKind::Number { text, .. } => edit_number(text, key),
        FormFieldKind::Boolean(value) => {
            if matches!(
                key.code,
                KeyCode::Left | KeyCode::Right | KeyCode::Char(' ')
            ) {
                *value = !*value;
            }
        }
        FormFieldKind::Enum { options, selected } => {
            let count = options.len().max(1);
            match key.code {
                KeyCode::Left => *selected = (*selected + count - 1) % count,
                KeyCode::Right | KeyCode::Char(' ') => *selected = (*selected + 1) % count,
                _ => {}
            }
        }
    }
}
