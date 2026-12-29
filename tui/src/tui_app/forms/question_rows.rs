use ratatui::style::{Modifier, Style};
use rust_i18n::t;

use super::form_body::{FormBody, FormInputRow, FormRow, plain_style};
use crate::strings::forms;
use crate::tui_app::hit_targets::HitTarget;
use crate::tui_app::question_form::{
    QuestionFocus, QuestionForm, QuestionItem, QuestionKind, yes_or_no,
};
use crate::tui_app::theme::{accent_style, notice_style, ok_style, text_muted_style, warn_style};

pub(super) fn push_question(body: &mut FormBody, form: &QuestionForm, item: &QuestionItem) {
    let required = if item.required { " *" } else { "" };
    body.push_heading(&format!("{}{required}", item.label));
    if let Some(description) = &item.description {
        body.push_text(description, notice_style());
    }
    body.push_blank();
    match &item.kind {
        QuestionKind::SingleChoice { options, .. } | QuestionKind::MultiChoice { options, .. } => {
            for (index, option) in options.iter().enumerate() {
                let description = option.description.as_deref();
                push_option(body, form, item, index, &option.label, description);
            }
        }
        QuestionKind::Boolean(_) => {
            for (index, answer) in [true, false].into_iter().enumerate() {
                push_option(body, form, item, index, &yes_or_no(answer), None);
            }
        }
        QuestionKind::Text(input) | QuestionKind::Number { text: input, .. } => {
            let edited = form.focus == QuestionFocus::Options;
            let placeholder = match item.kind {
                QuestionKind::Number { .. } => t!(forms::NUMBER_PLACEHOLDER),
                _ => t!(forms::ANSWER_PLACEHOLDER),
            };
            body.push_input_row(&FormInputRow {
                focused: edited,
                edited,
                lead: String::new(),
                lead_style: None,
                input,
                placeholder: &placeholder,
                target: Some(HitTarget::FormOption(0)),
            });
        }
    }
    push_own_answer(body, form, item);
    push_next(body, form, item);
    push_note(body, form, item);
}

fn row_has_focus(form: &QuestionForm, item: &QuestionItem, row: usize) -> bool {
    form.focus == QuestionFocus::Options && item.cursor == row
}

fn row_number(row: usize) -> String {
    match row {
        0..9 => format!("{} ", row + 1),
        _ => "  ".to_owned(),
    }
}

fn choice_mark(item: &QuestionItem, chosen: bool) -> &'static str {
    match (&item.kind, chosen) {
        (QuestionKind::MultiChoice { .. }, true) => "[✓]",
        (QuestionKind::MultiChoice { .. }, false) => "[ ]",
        (_, true) => "✓",
        (_, false) => " ",
    }
}

fn choice_mark_style(item: &QuestionItem, chosen: bool) -> Style {
    if !chosen {
        return text_muted_style();
    }
    match item.kind {
        QuestionKind::MultiChoice { .. } => ok_style(),
        _ => accent_style().add_modifier(Modifier::BOLD),
    }
}

fn push_option(
    body: &mut FormBody,
    form: &QuestionForm,
    item: &QuestionItem,
    index: usize,
    label: &str,
    description: Option<&str>,
) {
    let chosen = item.option_is_chosen(index);
    let mark = choice_mark(item, chosen);
    body.push_row(&FormRow {
        focused: row_has_focus(form, item, index),
        lead: format!("{}{mark} ", row_number(index)),
        lead_style: Some(choice_mark_style(item, chosen)),
        label,
        style: plain_style(),
        description,
        target: HitTarget::FormOption(index),
    });
}

fn push_own_answer(body: &mut FormBody, form: &QuestionForm, item: &QuestionItem) {
    let Some(row) = item.other_row() else {
        return;
    };
    let edited = form.focus == QuestionFocus::Other;
    let chosen = item.own_answer().is_some();
    let mark = choice_mark(item, chosen);
    body.push_input_row(&FormInputRow {
        focused: edited || row_has_focus(form, item, row),
        edited,
        lead: format!("{}{mark} {}", row_number(row), t!(forms::OTHER)),
        lead_style: Some(choice_mark_style(item, chosen)),
        input: &item.other_input,
        placeholder: &t!(forms::OTHER_PLACEHOLDER),
        target: Some(HitTarget::FormOption(row)),
    });
}

fn push_next(body: &mut FormBody, form: &QuestionForm, item: &QuestionItem) {
    let Some(row) = item.next_row() else {
        return;
    };
    let label = if form.has_one_question() {
        t!(forms::SUBMIT_ANSWERS)
    } else {
        t!(forms::NEXT)
    };
    body.push_row(&FormRow {
        focused: row_has_focus(form, item, row),
        lead: row_number(usize::MAX),
        lead_style: None,
        label: &label,
        style: accent_style(),
        description: None,
        target: HitTarget::FormOption(row),
    });
}

fn push_note(body: &mut FormBody, form: &QuestionForm, item: &QuestionItem) {
    let edited = form.focus == QuestionFocus::Note;
    let shortcut = match (item.is_choice(), edited) {
        (true, false) => "n ",
        (true, true) => "  ",
        (false, _) => "",
    };
    body.push_input_row(&FormInputRow {
        focused: edited,
        edited,
        lead: format!("{shortcut}{}", t!(forms::NOTE)),
        lead_style: None,
        input: &item.note_input,
        placeholder: &t!(forms::NOTE_PLACEHOLDER),
        target: Some(HitTarget::FormNote),
    });
}

pub(super) fn push_review(body: &mut FormBody, form: &QuestionForm) {
    body.push_heading(&t!(forms::REVIEW_ANSWERS));
    body.push_blank();
    for (index, item) in form.items.iter().enumerate() {
        let style = if item.is_answered() {
            plain_style()
        } else {
            warn_style()
        };
        body.push_row(&FormRow {
            focused: form.review_selected == index,
            lead: String::new(),
            lead_style: None,
            label: &format!("{} → {}", item.label, item.summary_text()),
            style,
            description: None,
            target: HitTarget::FormTab(index),
        });
    }
    let unanswered = form.items.iter().filter(|item| !item.is_answered()).count();
    match unanswered {
        0 => body.push_blank(),
        1 => body.push_text(&t!(forms::ONE_UNANSWERED), warn_style()),
        count => body.push_text(&t!(forms::SOME_UNANSWERED, count = count), warn_style()),
    }
    let buttons = [
        (
            t!(forms::SUBMIT_ANSWERS),
            accent_style(),
            HitTarget::FormSubmit,
        ),
        (
            t!(forms::DECLINE),
            text_muted_style(),
            HitTarget::FormDecline,
        ),
        (t!(forms::CANCEL), text_muted_style(), HitTarget::FormCancel),
    ];
    for (index, (label, style, target)) in buttons.into_iter().enumerate() {
        body.push_row(&FormRow {
            focused: form.review_selected == form.items.len() + index,
            lead: String::new(),
            lead_style: None,
            label: &label,
            style,
            description: None,
            target,
        });
    }
}
