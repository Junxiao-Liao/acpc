use ratatui::style::{Modifier, Style};
use rust_i18n::t;

use crate::strings::forms;
use crate::tui_app::form_state::{FormLayout, FormState};
use crate::tui_app::question_form::{
    QuestionFocus, QuestionForm, QuestionItem, QuestionKind, QuestionRow,
};
use crate::tui_app::theme::{text_muted_style, warn_style};

pub(super) fn form_key_hints(form: &FormState) -> (String, Style) {
    if form.resolving {
        return (t!(forms::SENDING).into_owned(), text_muted_style());
    }
    if form.confirm_cancel {
        return (
            t!(forms::CANCEL_WITHOUT_ANSWERING).into_owned(),
            warn_style().add_modifier(Modifier::BOLD),
        );
    }
    let keys = match &form.layout {
        FormLayout::Fields(fields) => vec![
            (fields.fields.len() > 1).then_some(forms::KEYS_MOVE),
            Some(forms::KEYS_SUBMIT),
            Some(forms::KEYS_DECLINE),
            Some(forms::KEYS_CANCEL),
        ],
        FormLayout::Questions(questions) => match questions.current_item() {
            Some(item) => question_keys(questions, item),
            None => vec![
                Some(forms::KEYS_MOVE),
                Some(forms::KEYS_SELECT),
                Some(forms::KEYS_QUESTIONS),
                Some(forms::KEYS_CANCEL),
            ],
        },
    };
    let hints = keys
        .into_iter()
        .flatten()
        .map(|key| t!(key))
        .collect::<Vec<_>>()
        .join(" · ");
    (hints, text_muted_style())
}

fn question_keys(form: &QuestionForm, item: &QuestionItem) -> Vec<Option<&'static str>> {
    let finish = if form.has_one_question() {
        forms::KEYS_SUBMIT
    } else {
        forms::KEYS_NEXT
    };
    match form.focus {
        QuestionFocus::Note => return vec![Some(forms::KEYS_DONE)],
        QuestionFocus::Other => return vec![Some(finish), Some(forms::KEYS_BACK_TO_OPTIONS)],
        QuestionFocus::Options => {}
    }
    let enter = match (item.row(item.cursor), &item.kind) {
        (Some(QuestionRow::Other), _) => forms::KEYS_WRITE,
        (Some(QuestionRow::Option(_)), QuestionKind::MultiChoice { .. }) => forms::KEYS_TOGGLE,
        (Some(QuestionRow::Option(_)), _) if !form.has_one_question() => forms::KEYS_CHOOSE,
        _ => finish,
    };
    let last = if form.has_one_question() {
        forms::KEYS_DECLINE
    } else {
        forms::KEYS_QUESTIONS
    };
    vec![
        item.is_choice().then_some(forms::KEYS_MOVE),
        Some(enter),
        Some(last),
        Some(forms::KEYS_CANCEL),
    ]
}
