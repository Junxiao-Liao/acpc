use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::form_input::edit_number;
use crate::tui_app::question_form::{FormAction, QuestionFocus, QuestionForm};

pub(super) fn handle_question_key(form: &mut QuestionForm, key: KeyEvent) -> Option<FormAction> {
    if form.is_in_review() {
        return handle_review_key(form, key.code);
    }
    match key.code {
        KeyCode::Tab | KeyCode::BackTab if form.focus != QuestionFocus::Options => {}
        KeyCode::Tab => form.next_tab(),
        KeyCode::BackTab => form.previous_tab(),
        KeyCode::Up => form.move_up(),
        KeyCode::Down => form.move_down(),
        KeyCode::Enter => return form.confirm(),
        _ if form.edits_a_number() => {
            if let Some(input) = form.edited_text() {
                edit_number(input, key);
            }
        }
        _ => match form.edited_text() {
            Some(input) => {
                input.handle_key(key);
            }
            None => return handle_option_key(form, key),
        },
    }
    None
}

fn handle_option_key(form: &mut QuestionForm, key: KeyEvent) -> Option<FormAction> {
    if key
        .modifiers
        .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
    {
        return None;
    }
    match key.code {
        KeyCode::Home => form.move_to(0),
        KeyCode::End => form.move_to(usize::MAX),
        KeyCode::Char('n' | 'N') => form.focus = QuestionFocus::Note,
        KeyCode::Char(' ') => form.mark_option_under_cursor(),
        KeyCode::Char(digit @ '1'..='9') => {
            return form.activate_row(digit as usize - '1' as usize);
        }
        _ => {}
    }
    None
}

fn handle_review_key(form: &mut QuestionForm, code: KeyCode) -> Option<FormAction> {
    let answers = form.items.len();
    let last_row = answers + 2;
    match code {
        KeyCode::BackTab => form.previous_tab(),
        KeyCode::Tab => form.go_to_tab(0),
        KeyCode::Up => form.review_selected = form.review_selected.saturating_sub(1),
        KeyCode::Down => form.review_selected = (form.review_selected + 1).min(last_row),
        KeyCode::Home => form.review_selected = 0,
        KeyCode::End => form.review_selected = last_row,
        KeyCode::Enter => match form.review_selected.checked_sub(answers) {
            None => form.go_to_tab(form.review_selected),
            Some(0) => return Some(FormAction::Submit),
            Some(1) => return Some(FormAction::Decline),
            Some(_) => return Some(FormAction::Cancel),
        },
        _ => {}
    }
    None
}
