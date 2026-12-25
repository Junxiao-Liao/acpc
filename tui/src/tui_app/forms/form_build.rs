use std::collections::HashSet;

use acpc_core::approvals::FormFieldView;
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

struct CompanionNames {
    other: [String; 2],
    note: String,
}

impl CompanionNames {
    fn for_question(name: &str) -> Self {
        if name == "answer" {
            Self {
                other: ["other".to_owned(), "custom".to_owned()],
                note: "note".to_owned(),
            }
        } else {
            Self {
                other: [format!("{name}_other"), format!("{name}_custom")],
                note: format!("{name}_note"),
            }
        }
    }
}

struct CompanionField {
    key: String,
    default: String,
}

#[derive(Default)]
struct QuestionCompanions {
    other: Option<CompanionField>,
    note: Option<CompanionField>,
}

fn is_free_text(field: &FormFieldView) -> bool {
    field.kind == "string" && field.choices.is_empty()
}

fn default_text(field: &FormFieldView) -> &str {
    field
        .default
        .as_ref()
        .and_then(Value::as_str)
        .unwrap_or_default()
}

fn companion_field_indexes(fields: &[FormFieldView]) -> HashSet<usize> {
    fields
        .iter()
        .enumerate()
        .flat_map(|(base_idx, base)| {
            let names = CompanionNames::for_question(&base.name);
            fields
                .iter()
                .enumerate()
                .filter(move |(idx, candidate)| {
                    *idx != base_idx
                        && is_free_text(candidate)
                        && (names.other.contains(&candidate.name) || names.note == candidate.name)
                })
                .map(|(idx, _)| idx)
        })
        .collect()
}

fn take_question_companions(
    fields: &[FormFieldView],
    question_idx: usize,
    question: &FormFieldView,
    consumed: &mut HashSet<usize>,
) -> QuestionCompanions {
    let names = CompanionNames::for_question(&question.name);
    let mut companions = QuestionCompanions::default();
    for (idx, candidate) in fields.iter().enumerate() {
        if idx == question_idx || consumed.contains(&idx) || !is_free_text(candidate) {
            continue;
        }
        let slot = if companions.other.is_none() && names.other.contains(&candidate.name) {
            &mut companions.other
        } else if companions.note.is_none() && names.note == candidate.name {
            &mut companions.note
        } else {
            continue;
        };
        *slot = Some(CompanionField {
            key: candidate.name.clone(),
            default: default_text(candidate).to_owned(),
        });
        consumed.insert(idx);
    }
    companions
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

fn build_question_item(field: &FormFieldView, companions: QuestionCompanions) -> QuestionItem {
    let kind = build_question_kind(field);
    let cursor = match &kind {
        QuestionKind::SingleChoice {
            chosen: Some(chosen),
            ..
        } => *chosen,
        QuestionKind::Boolean(Some(false)) => 1,
        _ => 0,
    };
    let (other_key, other_default) = split_companion(companions.other);
    let (note_key, note_default) = split_companion(companions.note);
    QuestionItem {
        key: field.name.clone(),
        label: field.title.clone().unwrap_or_else(|| field.name.clone()),
        description: field.description.clone(),
        required: field.required,
        kind,
        cursor,
        other_key,
        other_input: TextInput::new(other_default),
        note_key,
        note_input: TextInput::new(note_default),
    }
}

fn split_companion(companion: Option<CompanionField>) -> (Option<String>, String) {
    companion.map_or_default(|field| (Some(field.key), field.default))
}

pub(crate) fn build_question_form(fields: &[FormFieldView]) -> QuestionForm {
    let companion_indexes = companion_field_indexes(fields);
    let mut consumed = HashSet::new();
    let mut items = Vec::new();
    for (idx, field) in fields.iter().enumerate() {
        if consumed.contains(&idx) || companion_indexes.contains(&idx) {
            continue;
        }
        let companions = take_question_companions(fields, idx, field, &mut consumed);
        items.push(build_question_item(field, companions));
    }
    QuestionForm::new(items)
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
