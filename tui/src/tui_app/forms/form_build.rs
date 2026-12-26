use std::collections::HashSet;

use acpc_core::approvals::{FormFieldView, QuestionPart};
use acpc_protocol::elicitation::FormNote;
use serde_json::{Map, Number, Value};

use rust_i18n::t;

use crate::strings::forms;
use crate::tui_app::form_state::{FormField, FormFieldKind};
use crate::tui_app::question_form::{QuestionForm, QuestionItem, QuestionKind};
use crate::tui_app::text_input::TextInput;

pub(crate) fn build_fields(fields: &[FormFieldView]) -> Vec<FormField> {
    fields
        .iter()
        .map(|field| FormField {
            key: field.name.clone(),
            label: field.title.clone().unwrap_or_else(|| field.name.clone()),
            required: field.required,
            kind: build_field_kind(field),
        })
        .collect()
}

fn build_field_kind(field: &FormFieldView) -> FormFieldKind {
    match field.kind {
        "boolean" => FormFieldKind::Boolean(default_answer(field).unwrap_or(false)),
        "integer" | "number" => FormFieldKind::Number {
            text: default_number(field),
            integer: field.kind == "integer",
        },
        _ if !field.choices.is_empty() => FormFieldKind::Enum {
            options: field.choices.clone(),
            selected: default_choice(field).unwrap_or(0),
        },
        _ => FormFieldKind::Text(TextInput::new(default_text(field))),
    }
}

pub(crate) fn should_use_question_layout(fields: &[FormFieldView]) -> bool {
    if fields.iter().any(|field| {
        field.name == "answer"
            || field.name.starts_with("question_")
            || field.kind == "array"
            || field.description.is_some()
            || field.part_of.is_some()
            || field
                .choices
                .iter()
                .any(|c| c.description.is_some() || c.label.len() > 28)
            || field.title.as_deref().is_some_and(|t| t.len() > 28)
    }) {
        return true;
    }
    if fields
        .iter()
        .filter(|field| !field.choices.is_empty())
        .count()
        >= 2
    {
        return true;
    }
    matches!(fields, [only_field] if !only_field.choices.is_empty())
}

fn default_text(field: &FormFieldView) -> &str {
    field
        .default
        .as_ref()
        .and_then(Value::as_str)
        .unwrap_or_default()
}

fn field_for_part<'a>(
    fields: &'a [FormFieldView],
    question: &FormFieldView,
    part: QuestionPart,
) -> Option<&'a FormFieldView> {
    fields.iter().find(|field| {
        field
            .part_of
            .as_ref()
            .is_some_and(|known| known.question == question.name && known.part == part)
    })
}

fn default_choice(field: &FormFieldView) -> Option<usize> {
    let value = field.default.as_ref().and_then(Value::as_str)?;
    field
        .choices
        .iter()
        .position(|choice| choice.value == value)
}

fn default_answer(field: &FormFieldView) -> Option<bool> {
    field.default.as_ref().and_then(Value::as_bool)
}

fn default_number(field: &FormFieldView) -> TextInput {
    TextInput::new(field.default.as_ref().map_or_default(Value::to_string))
}

fn build_question_kind(field: &FormFieldView) -> QuestionKind {
    match field.kind {
        "array" => {
            let defaults: HashSet<&str> = field
                .default
                .as_ref()
                .and_then(Value::as_array)
                .map_or_default(|values| values.iter().filter_map(Value::as_str).collect());
            QuestionKind::MultiChoice {
                options: field.choices.clone(),
                checked: field
                    .choices
                    .iter()
                    .map(|choice| defaults.contains(choice.value.as_str()))
                    .collect(),
            }
        }
        "boolean" => QuestionKind::Boolean(default_answer(field)),
        "integer" | "number" => QuestionKind::Number {
            text: default_number(field),
            integer: field.kind == "integer",
        },
        _ if !field.choices.is_empty() => QuestionKind::SingleChoice {
            options: field.choices.clone(),
            chosen: default_choice(field),
        },
        _ => QuestionKind::Text(TextInput::new(default_text(field))),
    }
}

fn build_question_item(fields: &[FormFieldView], question: &FormFieldView) -> QuestionItem {
    let kind = build_question_kind(question);
    let cursor = match &kind {
        QuestionKind::SingleChoice {
            chosen: Some(chosen),
            ..
        } => *chosen,
        QuestionKind::Boolean(Some(false)) => 1,
        _ => 0,
    };
    let key_and_input = |part| {
        let field = field_for_part(fields, question, part);
        (
            field.map(|field| field.name.clone()),
            TextInput::new(field.map_or_default(default_text)),
        )
    };
    let (other_key, other_input) = key_and_input(QuestionPart::OwnAnswer);
    let (note_key, note_input) = key_and_input(QuestionPart::Note);
    QuestionItem {
        key: question.name.clone(),
        label: question
            .title
            .clone()
            .unwrap_or_else(|| question.name.clone()),
        description: question.description.clone(),
        required: question.required,
        kind,
        cursor,
        other_key,
        other_input,
        note_key,
        note_input,
    }
}

pub(crate) fn build_question_form(fields: &[FormFieldView]) -> QuestionForm {
    QuestionForm::new(
        fields
            .iter()
            .filter(|field| field.part_of.is_none())
            .map(|question| build_question_item(fields, question))
            .collect(),
    )
}

pub(crate) fn build_field_answer(fields: &[FormField]) -> Result<Map<String, Value>, String> {
    let mut content = Map::new();
    for field in fields {
        match &field.kind {
            FormFieldKind::Text(value) => {
                let value = value.value();
                if value.is_empty() && !field.required {
                    continue;
                }
                if value.is_empty() && field.required {
                    return Err(t!(forms::FIELD_REQUIRED, label = field.label).into_owned());
                }
                content.insert(field.key.clone(), Value::String(value.to_owned()));
            }
            FormFieldKind::Number { text, integer } => {
                let trimmed = text.value().trim();
                if trimmed.is_empty() && !field.required {
                    continue;
                }
                let number = parse_number(trimmed, *integer).ok_or_else(|| {
                    let message = if *integer {
                        forms::FIELD_MUST_BE_INTEGER
                    } else {
                        forms::FIELD_MUST_BE_NUMBER
                    };
                    t!(message, label = field.label).into_owned()
                })?;
                content.insert(field.key.clone(), number);
            }
            FormFieldKind::Boolean(value) => {
                content.insert(field.key.clone(), Value::Bool(*value));
            }
            FormFieldKind::Enum { options, selected } => {
                if let Some(choice) = options.get(*selected) {
                    content.insert(field.key.clone(), Value::String(choice.value.clone()));
                }
            }
        }
    }
    Ok(content)
}

pub(crate) struct QuestionProblem {
    pub question: usize,
    pub message: String,
}

pub(crate) fn build_question_answer(
    form: &QuestionForm,
) -> Result<(Map<String, Value>, Vec<FormNote>), QuestionProblem> {
    let mut content = Map::new();
    let mut unattached_notes = Vec::new();
    for (question, item) in form.items.iter().enumerate() {
        add_answer(item, &mut content).map_err(|message| QuestionProblem {
            question,
            message: t!(message).into_owned(),
        })?;
        let Some(note) = item.trimmed_note() else {
            continue;
        };
        if !attach_note(item, &note, &mut content) {
            unattached_notes.push(FormNote {
                key: item.key.clone(),
                note,
            });
        }
    }
    Ok((content, unattached_notes))
}

fn add_answer(item: &QuestionItem, content: &mut Map<String, Value>) -> Result<(), &'static str> {
    if let (Some(key), Some(text)) = (&item.other_key, item.own_answer()) {
        content.insert(key.clone(), Value::String(text));
    }
    let answer = match &item.kind {
        QuestionKind::SingleChoice { options, .. } => options
            .iter()
            .enumerate()
            .find(|(index, _)| item.option_is_chosen(*index))
            .map(|(_, choice)| Value::String(choice.value.clone())),
        QuestionKind::MultiChoice { options, .. } => {
            let picked = options
                .iter()
                .enumerate()
                .filter(|(index, _)| item.option_is_chosen(*index))
                .map(|(_, choice)| Value::String(choice.value.clone()))
                .collect::<Vec<_>>();
            (!picked.is_empty()).then_some(Value::Array(picked))
        }
        QuestionKind::Text(input) => match input.value().trim() {
            "" => None,
            text => Some(Value::String(text.to_owned())),
        },
        QuestionKind::Number { text, integer } => match text.value().trim() {
            "" if !item.required => None,
            number => Some(parse_number(number, *integer).ok_or(if *integer {
                forms::PLEASE_ENTER_INTEGER
            } else {
                forms::PLEASE_ENTER_NUMBER
            })?),
        },
        QuestionKind::Boolean(answer) => answer.map(Value::Bool),
    };
    if let Some(answer) = answer {
        content.insert(item.key.clone(), answer);
    } else if item.required && !item.is_answered() {
        return Err(match item.kind {
            QuestionKind::MultiChoice { .. } => forms::PLEASE_SELECT_ONE,
            _ => forms::PLEASE_ANSWER,
        });
    }
    Ok(())
}

fn attach_note(item: &QuestionItem, note: &str, content: &mut Map<String, Value>) -> bool {
    if let Some(key) = &item.note_key {
        content.insert(key.clone(), Value::String(note.to_owned()));
        return true;
    }
    let free_text_key = match item.kind {
        QuestionKind::Text(_) => Some(&item.key),
        _ => item.other_key.as_ref(),
    };
    let Some(Value::String(answer)) = free_text_key.and_then(|key| content.get_mut(key)) else {
        return false;
    };
    answer.push_str(&t!(forms::NOTE_INSIDE_ANSWER, note = note));
    true
}

fn parse_number(text: &str, integer: bool) -> Option<Value> {
    let number = if integer {
        text.parse::<i64>().ok().map(Number::from)
    } else {
        text.parse::<f64>().ok().and_then(Number::from_f64)
    };
    number.map(Value::Number)
}
