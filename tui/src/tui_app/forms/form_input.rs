use acpc_protocol::elicitation::FormDecision;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::tui_app::form_state::{
    FormFieldKind, FormLayout, FormState, QuestionFocus, QuestionForm, QuestionKind,
};
use crate::tui_app::input::UiAction;
use crate::tui_app::state::TuiState;

pub fn handle_form_paste(form: &mut FormState, text: &str) {
    match &mut form.layout {
        FormLayout::RawJson => form.raw_json.insert_str(text),
        FormLayout::CompactFields => {
            if let Some(field) = form.fields.get_mut(form.selected) {
                match &mut field.kind {
                    FormFieldKind::Text(input) | FormFieldKind::Number { text: input, .. } => {
                        input.insert_str(text);
                    }
                    _ => {}
                }
            }
        }
        FormLayout::Questions(qform) => {
            qform.follow_focus = true;
            let focus = qform.focus;
            let mut next_focus = focus;
            if let Some(item) = qform.current_item_mut() {
                match focus {
                    QuestionFocus::Other => item.other_input.insert_str(text),
                    QuestionFocus::Note => item.note_input.insert_str(text),
                    QuestionFocus::Options => match &mut item.kind {
                        QuestionKind::Text(input) | QuestionKind::Number { text: input, .. } => {
                            input.insert_str(text);
                        }
                        _ if item.other_key.is_some() => {
                            next_focus = QuestionFocus::Other;
                            item.other_input.insert_str(text);
                        }
                        _ if item.note_key.is_some() => {
                            next_focus = QuestionFocus::Note;
                            item.note_input.insert_str(text);
                        }
                        _ => {}
                    },
                }
            }
            qform.focus = next_focus;
        }
    }
}

pub fn handle_form_esc(form: &mut FormState) -> Option<UiAction> {
    if form.resolving {
        return Some(UiAction::None);
    }
    if form.confirm_cancel {
        form.confirm_cancel = false;
        return Some(UiAction::None);
    }
    if let FormLayout::Questions(qform) = &mut form.layout
        && !qform.is_in_review()
        && matches!(qform.focus, QuestionFocus::Other | QuestionFocus::Note)
    {
        qform.focus = QuestionFocus::Options;
        return Some(UiAction::None);
    }
    form.confirm_cancel = true;
    Some(UiAction::None)
}

pub fn handle_form_key(
    form: &mut FormState,
    state: &mut TuiState,
    key: KeyEvent,
    keep_overlay: &mut bool,
) -> UiAction {
    if key.code != KeyCode::Enter {
        let had_error = !form.error.is_empty();
        if had_error && state.notifications.notice == form.error {
            state.notifications.notice.clear();
        }
        form.error.clear();
        if had_error
            && let FormLayout::Questions(qform) = &mut form.layout
        {
            qform.scroll = 0;
        }
    }
    if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('f') {
        *keep_overlay = false;
        state.overlay.form_minimized = true;
        return UiAction::None;
    }
    if form.resolving {
        return UiAction::None;
    }
    if form.confirm_cancel {
        match key.code {
            KeyCode::Enter | KeyCode::Char('y') | KeyCode::Char('Y') => {
                form.confirm_cancel = false;
                form.resolving = true;
                return UiAction::ResolveForm(form.decision_id, FormDecision::Cancel);
            }
            KeyCode::Char('n') | KeyCode::Char('N') => {
                form.confirm_cancel = false;
            }
            _ => {}
        }
        return UiAction::None;
    }
    if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('d') {
        form.resolving = true;
        return UiAction::ResolveForm(form.decision_id, FormDecision::Decline);
    }
    match form.layout {
        FormLayout::RawJson => handle_raw_json_key(form, state, key),
        FormLayout::CompactFields => handle_compact_fields_key(form, state, key),
        FormLayout::Questions(_) => handle_question_form_key(form, state, key),
    }
}

pub(crate) fn submit_form(form: &mut FormState, state: &mut TuiState) -> UiAction {
    match form.build_answer() {
        Ok((content, notes)) => {
            form.resolving = true;
            UiAction::ResolveForm(
                form.decision_id,
                FormDecision::Accept {
                    content,
                    notes: if notes.is_empty() { None } else { Some(notes) },
                },
            )
        }
        Err(message) => {
            form.error = message.clone();
            if let FormLayout::Questions(qform) = &mut form.layout {
                qform.scroll = 0;
                qform.follow_focus = false;
            }
            state.notifications.notice = message;
            UiAction::None
        }
    }
}

fn handle_raw_json_key(form: &mut FormState, state: &mut TuiState, key: KeyEvent) -> UiAction {
    match key.code {
        KeyCode::Enter => submit_form(form, state),
        _ => {
            form.raw_json.handle_key(key);
            UiAction::None
        }
    }
}

fn handle_question_form_key(form: &mut FormState, state: &mut TuiState, key: KeyEvent) -> UiAction {
    let in_grace = form.in_grace();
    let FormLayout::Questions(qform) = &mut form.layout else {
        return UiAction::None;
    };
    qform.follow_focus = true;
    if qform.is_in_review() {
        return handle_review_key(form, state, key, in_grace);
    }
    if qform.is_editing_text() {
        return handle_question_text_key(form, state, key);
    }
    let has_tabs = !qform.hide_submit_tab();
    let no_mod = !key
        .modifiers
        .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT);
    match key.code {
        KeyCode::Tab if has_tabs => {
            qform.next_tab();
            UiAction::None
        }
        KeyCode::BackTab if has_tabs => {
            qform.prev_tab();
            UiAction::None
        }
        KeyCode::Up => {
            if let Some(item) = qform.current_item_mut() {
                item.cursor = item.cursor.saturating_sub(1);
            }
            UiAction::None
        }
        KeyCode::Down => {
            if let Some(item) = qform.current_item_mut() {
                let rows = item.row_count();
                if item.cursor + 1 < rows {
                    item.cursor += 1;
                }
            }
            UiAction::None
        }
        KeyCode::Home | KeyCode::End => {
            if let Some(item) = qform.current_item_mut() {
                item.cursor = if key.code == KeyCode::End {
                    item.row_count().saturating_sub(1)
                } else {
                    0
                };
            }
            UiAction::None
        }
        KeyCode::Char('n') | KeyCode::Char('N') if no_mod => {
            if qform.current_item().is_some() {
                qform.focus = QuestionFocus::Note;
            }
            UiAction::None
        }
        KeyCode::Char(' ') if no_mod => {
            toggle_current_option(qform);
            UiAction::None
        }
        KeyCode::Char(ch @ '1'..='9') if no_mod => {
            let idx = (ch as usize) - ('1' as usize);
            activate_question_row(form, state, idx, in_grace)
        }
        KeyCode::Enter => {
            let cursor = qform.current_item().map(|item| item.cursor).unwrap_or(0);
            activate_question_row(form, state, cursor, in_grace)
        }
        _ => UiAction::None,
    }
}

fn handle_review_key(
    form: &mut FormState,
    state: &mut TuiState,
    key: KeyEvent,
    in_grace: bool,
) -> UiAction {
    let FormLayout::Questions(qform) = &mut form.layout else {
        return UiAction::None;
    };
    match key.code {
        KeyCode::BackTab => {
            qform.prev_tab();
            UiAction::None
        }
        KeyCode::Tab => {
            qform.go_to_tab(0);
            UiAction::None
        }
        KeyCode::Up => {
            qform.review_selected = qform.review_selected.saturating_sub(1);
            UiAction::None
        }
        KeyCode::Down => {
            qform.review_selected = (qform.review_selected + 1).min(qform.items.len() + 2);
            UiAction::None
        }
        KeyCode::Home | KeyCode::End => {
            qform.review_selected = if key.code == KeyCode::End {
                qform.items.len() + 2
            } else {
                0
            };
            UiAction::None
        }
        KeyCode::Enter if !in_grace => {
            if qform.review_selected < qform.items.len() {
                let tab = qform.review_selected;
                qform.go_to_tab(tab);
                UiAction::None
            } else {
                match qform.review_selected - qform.items.len() {
                    0 => submit_form(form, state),
                    decision_index => {
                        form.resolving = true;
                        if decision_index == 1 {
                            UiAction::ResolveForm(form.decision_id, FormDecision::Decline)
                        } else {
                            UiAction::ResolveForm(form.decision_id, FormDecision::Cancel)
                        }
                    }
                }
            }
        }
        _ => UiAction::None,
    }
}

fn handle_question_text_key(form: &mut FormState, state: &mut TuiState, key: KeyEvent) -> UiAction {
    let FormLayout::Questions(qform) = &mut form.layout else {
        return UiAction::None;
    };
    let focus = qform.focus;
    match key.code {
        KeyCode::Tab | KeyCode::BackTab => return UiAction::None,
        KeyCode::Up if focus != QuestionFocus::Options => {
            qform.focus = QuestionFocus::Options;
            return UiAction::None;
        }
        KeyCode::Down if focus != QuestionFocus::Note => {
            qform.focus = QuestionFocus::Note;
            return UiAction::None;
        }
        KeyCode::Enter => {
            if focus == QuestionFocus::Note {
                qform.focus = QuestionFocus::Options;
                return UiAction::None;
            }
            if focus == QuestionFocus::Other {
                if let Some(item) = qform.current_item_mut()
                    && let Some(other_idx) = item.other_row_index()
                    && let QuestionKind::SingleChoice { chosen, .. } = &mut item.kind
                {
                    *chosen = Some(other_idx);
                }
                qform.focus = QuestionFocus::Options;
            }
            if qform.hide_submit_tab() {
                return submit_form(form, state);
            }
            qform.advance_tab();
            return UiAction::None;
        }
        _ => {}
    }
    if let Some(item) = qform.current_item_mut() {
        match focus {
            QuestionFocus::Other => {
                item.other_input.handle_key(key);
            }
            QuestionFocus::Note => {
                item.note_input.handle_key(key);
            }
            QuestionFocus::Options => match &mut item.kind {
                QuestionKind::Text(input) => {
                    input.handle_key(key);
                }
                QuestionKind::Number { text, .. } => {
                    let allowed = match key.code {
                        KeyCode::Char(ch) => {
                            ch.is_ascii_digit()
                                || matches!(ch, '.' | '-' | '+' | 'e' | 'E')
                                || key
                                    .modifiers
                                    .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
                        }
                        _ => true,
                    };
                    if allowed {
                        text.handle_key(key);
                    }
                }
                _ => {}
            },
        }
    }
    UiAction::None
}

fn toggle_current_option(qform: &mut QuestionForm) {
    let Some(item) = qform.current_item_mut() else {
        return;
    };
    let cursor = item.cursor;
    match &mut item.kind {
        QuestionKind::MultiChoice { checked, .. } => {
            if let Some(slot) = checked.get_mut(cursor) {
                *slot = !*slot;
            }
        }
        QuestionKind::Boolean(val) => *val = !*val,
        _ => {}
    }
}

pub fn activate_question_row(
    form: &mut FormState,
    state: &mut TuiState,
    row_idx: usize,
    in_grace: bool,
) -> UiAction {
    let FormLayout::Questions(qform) = &mut form.layout else {
        return UiAction::None;
    };
    let hide_submit = qform.hide_submit_tab();
    let Some(item) = qform.current_item_mut() else {
        return UiAction::None;
    };
    let other_idx = item.other_row_index();
    let done_idx = item.done_row_index();
    match &mut item.kind {
        QuestionKind::SingleChoice { options, chosen } => {
            if row_idx < options.len() {
                item.cursor = row_idx;
                *chosen = Some(row_idx);
                if hide_submit {
                    if in_grace {
                        return UiAction::None;
                    }
                    return submit_form(form, state);
                }
                qform.advance_tab();
            } else if other_idx == Some(row_idx) {
                item.cursor = row_idx;
                *chosen = Some(row_idx);
                qform.focus = QuestionFocus::Other;
            }
        }
        QuestionKind::MultiChoice { options, checked } => {
            if row_idx < options.len() {
                item.cursor = row_idx;
                if let Some(slot) = checked.get_mut(row_idx) {
                    *slot = !*slot;
                }
            } else if other_idx == Some(row_idx) {
                item.cursor = row_idx;
                qform.focus = QuestionFocus::Other;
            } else if done_idx == Some(row_idx) {
                qform.advance_tab();
            }
        }
        QuestionKind::Boolean(val) => {
            *val = !*val;
            qform.advance_tab();
        }
        QuestionKind::Text(_) | QuestionKind::Number { .. } => {
            qform.advance_tab();
        }
    }
    UiAction::None
}

fn handle_compact_fields_key(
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
