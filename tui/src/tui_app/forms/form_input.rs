use acpc_protocol::elicitation::FormDecision;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::form_input_fields::handle_fields_key;
use super::form_input_questions::handle_question_key;
use crate::tui_app::form_state::{FormFieldKind, FormLayout, FormState};
use crate::tui_app::input::UiAction;
use crate::tui_app::question_form::{FormAction, QuestionFocus, QuestionForm};
use crate::tui_app::text_input::TextInput;

pub(crate) fn handle_form_paste(form: &mut FormState, text: &str) {
    form.scrolled_to = None;
    let input = match &mut form.layout {
        FormLayout::Fields(fields) => match fields.fields.get_mut(fields.selected) {
            Some(field) => match &mut field.kind {
                FormFieldKind::Text(input) | FormFieldKind::Number { text: input, .. } => {
                    Some(input)
                }
                FormFieldKind::Boolean(_) | FormFieldKind::Enum { .. } => None,
            },
            None => None,
        },
        FormLayout::Questions(questions) => {
            focus_text_for_paste(questions);
            questions.edited_text()
        }
    };
    if let Some(input) = input {
        input.insert_str(text);
    }
}

fn focus_text_for_paste(form: &mut QuestionForm) {
    if form.edited_text().is_none()
        && let Some(item) = form.current_item()
    {
        form.focus = match (&item.other_key, &item.note_key) {
            (Some(_), _) => QuestionFocus::Other,
            (None, Some(_)) => QuestionFocus::Note,
            (None, None) => QuestionFocus::Options,
        };
    }
}

pub(crate) fn handle_form_esc(form: &mut FormState) {
    if form.resolving {
        return;
    }
    match &mut form.layout {
        FormLayout::Questions(questions)
            if !form.confirm_cancel
                && !questions.is_in_review()
                && questions.focus != QuestionFocus::Options =>
        {
            questions.focus = QuestionFocus::Options;
        }
        _ => form.confirm_cancel = !form.confirm_cancel,
    }
}

fn writes_beside_the_options(form: &FormState) -> bool {
    matches!(&form.layout, FormLayout::Questions(questions) if questions.focus != QuestionFocus::Options)
}

pub(crate) fn handle_form_key(form: &mut FormState, key: KeyEvent) -> UiAction {
    if form.resolving {
        return UiAction::None;
    }
    if key.code == KeyCode::Enter && form.in_grace() && !writes_beside_the_options(form) {
        form.note_opened_by_itself();
    }
    form.error.clear();
    form.scrolled_to = None;
    if form.confirm_cancel {
        form.confirm_cancel = false;
        return match key.code {
            KeyCode::Enter | KeyCode::Char('y' | 'Y') => carry_out(form, FormAction::Cancel),
            _ => UiAction::None,
        };
    }
    let declines = key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('d');
    let action = match &mut form.layout {
        _ if declines => Some(FormAction::Decline),
        FormLayout::Fields(fields) => handle_fields_key(fields, key),
        FormLayout::Questions(questions) => handle_question_key(questions, key),
    };
    action.map_or(UiAction::None, |action| carry_out(form, action))
}

pub(crate) fn carry_out(form: &mut FormState, action: FormAction) -> UiAction {
    if form.resolving {
        return UiAction::None;
    }
    let decision = match action {
        FormAction::Decline => FormDecision::Decline,
        FormAction::Cancel => FormDecision::Cancel,
        FormAction::Submit => match form.build_answer() {
            Ok(_) if form.in_grace() => return UiAction::None,
            Ok((content, notes)) => FormDecision::Accept {
                content,
                notes: (!notes.is_empty()).then_some(notes),
            },
            Err(message) => {
                form.error = message;
                return UiAction::None;
            }
        },
    };
    form.resolving = true;
    UiAction::ResolveForm(form.decision_id, decision)
}

pub(super) fn edit_number(input: &mut TextInput, key: KeyEvent) {
    let is_chord = key
        .modifiers
        .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT);
    let accepted = match key.code {
        KeyCode::Char(character) => {
            is_chord
                || character.is_ascii_digit()
                || matches!(character, '.' | '-' | '+' | 'e' | 'E')
        }
        _ => true,
    };
    if accepted {
        input.handle_key(key);
    }
}
