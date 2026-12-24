use std::collections::HashSet;

use acpc_core::approvals::FormFieldView;
use serde_json::{Map, Number, Value};

use rust_i18n::t;

use crate::strings::app;
use crate::tui_app::form_state::{
    FormField, FormFieldKind, QuestionFocus, QuestionForm, QuestionItem, QuestionKind,
};
use crate::tui_app::text_input::TextInput;

pub(crate) fn build_compact_kind(
    field: &FormFieldView,
    needs_raw_json: &mut bool,
) -> FormFieldKind {
    if field.kind == "string" && !field.choices.is_empty() {
        let selected = field
            .default
            .as_ref()
            .and_then(Value::as_str)
            .and_then(|value| {
                field
                    .choices
                    .iter()
                    .position(|choice| choice.value == value)
            })
            .unwrap_or(0);
        return FormFieldKind::Enum {
            options: field.choices.clone(),
            selected,
        };
    }
    if field.kind == "array" && !field.choices.is_empty() {
        let defaults: HashSet<&str> = field
            .default
            .as_ref()
            .and_then(Value::as_array)
            .map_or_default(|items| items.iter().filter_map(Value::as_str).collect());
        let checked = field
            .choices
            .iter()
            .map(|choice| defaults.contains(choice.value.as_str()))
            .collect();
        return FormFieldKind::MultiSelect {
            options: field.choices.clone(),
            checked,
            cursor: 0,
        };
    }
    match field.kind {
        "boolean" => FormFieldKind::Boolean(
            field
                .default
                .as_ref()
                .and_then(Value::as_bool)
                .unwrap_or(false),
        ),
        "integer" => FormFieldKind::Number {
            text: TextInput::new(field.default.as_ref().map_or_default(Value::to_string)),
            integer: true,
        },
        "number" => FormFieldKind::Number {
            text: TextInput::new(field.default.as_ref().map_or_default(Value::to_string)),
            integer: false,
        },
        "string" => FormFieldKind::Text(TextInput::new(
            field
                .default
                .as_ref()
                .and_then(Value::as_str)
                .unwrap_or_default(),
        )),
        _ => {
            *needs_raw_json = true;
            FormFieldKind::Text(TextInput::default())
        }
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

fn build_question_kind(field: &FormFieldView) -> QuestionKind {
    match field.kind {
        "array" if !field.choices.is_empty() => {
            let defaults: HashSet<&str> = field
                .default
                .as_ref()
                .and_then(Value::as_array)
                .map_or_default(|vals| vals.iter().filter_map(Value::as_str).collect());
            QuestionKind::MultiChoice {
                options: field.choices.clone(),
                checked: field
                    .choices
                    .iter()
                    .map(|choice| defaults.contains(choice.value.as_str()))
                    .collect(),
            }
        }
        "string" if !field.choices.is_empty() => QuestionKind::SingleChoice {
            options: field.choices.clone(),
            chosen: field
                .default
                .as_ref()
                .and_then(Value::as_str)
                .and_then(|val| field.choices.iter().position(|c| c.value == val)),
        },
        "boolean" => QuestionKind::Boolean(
            field
                .default
                .as_ref()
                .and_then(Value::as_bool)
                .unwrap_or(false),
        ),
        "integer" | "number" => QuestionKind::Number {
            text: TextInput::new(field.default.as_ref().map_or_default(Value::to_string)),
            integer: field.kind == "integer",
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
    QuestionForm {
        items,
        current: 0,
        focus: QuestionFocus::Options,
        review_selected: 0,
        scroll: 0,
        follow_focus: true,
    }
}

pub(crate) fn build_compact_answer(fields: &[FormField]) -> Result<Map<String, Value>, String> {
    let mut content = Map::new();
    for field in fields {
        match &field.kind {
            FormFieldKind::Text(value) => {
                let value = value.value();
                if value.is_empty() && !field.required {
                    continue;
                }
                if value.is_empty() && field.required {
                    return Err(t!(app::FIELD_REQUIRED, label = field.label).into_owned());
                }
                content.insert(field.key.clone(), Value::String(value.to_owned()));
            }
            FormFieldKind::Number { text, integer } => {
                let trimmed = text.value().trim();
                if trimmed.is_empty() && !field.required {
                    continue;
                }
                content.insert(
                    field.key.clone(),
                    parse_number(&field.label, trimmed, *integer)?,
                );
            }
            FormFieldKind::Boolean(value) => {
                content.insert(field.key.clone(), Value::Bool(*value));
            }
            FormFieldKind::Enum { options, selected } => {
                if let Some(choice) = options.get(*selected) {
                    content.insert(field.key.clone(), Value::String(choice.value.clone()));
                }
            }
            FormFieldKind::MultiSelect {
                options, checked, ..
            } => {
                let selected: Vec<Value> = options
                    .iter()
                    .zip(checked)
                    .filter(|&(_, &on)| on)
                    .map(|(choice, _)| Value::String(choice.value.clone()))
                    .collect();
                if selected.is_empty() && field.required {
                    return Err(t!(app::FIELD_REQUIRED, label = field.label).into_owned());
                }
                if !selected.is_empty() || field.required {
                    content.insert(field.key.clone(), Value::Array(selected));
                }
            }
        }
    }
    Ok(content)
}

pub(crate) fn build_question_answer(
    qform: &QuestionForm,
) -> Result<
    (
        Map<String, Value>,
        Vec<acpc_protocol::elicitation::FormNote>,
    ),
    String,
> {
    let mut content = Map::new();
    let mut unattached_notes = Vec::new();
    for item in &qform.items {
        let other = item.trimmed_other();
        match &item.kind {
            QuestionKind::SingleChoice { options, chosen } => {
                if let Some(idx) = *chosen
                    && let Some(choice) = options.get(idx)
                {
                    content.insert(item.key.clone(), Value::String(choice.value.clone()));
                } else if other.is_none() && item.required {
                    return Err(t!(app::PLEASE_ANSWER, label = item.label).into_owned());
                }
                if let (Some(key), Some(text)) = (&item.other_key, other) {
                    content.insert(key.clone(), Value::String(text));
                }
            }
            QuestionKind::MultiChoice { options, checked } => {
                let picked: Vec<Value> = options
                    .iter()
                    .zip(checked)
                    .filter(|&(_, &on)| on)
                    .map(|(choice, _)| Value::String(choice.value.clone()))
                    .collect();
                if !picked.is_empty() {
                    content.insert(item.key.clone(), Value::Array(picked));
                } else if other.is_none() && item.required {
                    return Err(t!(app::PLEASE_SELECT_ONE, label = item.label).into_owned());
                }
                if let (Some(key), Some(text)) = (&item.other_key, other) {
                    content.insert(key.clone(), Value::String(text));
                }
            }
            QuestionKind::Text(input) => {
                let text = input.value().trim();
                if text.is_empty() && item.required {
                    return Err(t!(app::FIELD_REQUIRED, label = item.label).into_owned());
                }
                if !text.is_empty() {
                    content.insert(item.key.clone(), Value::String(text.to_owned()));
                }
            }
            QuestionKind::Number { text, integer } => {
                let trimmed = text.value().trim();
                if !trimmed.is_empty() || item.required {
                    content.insert(
                        item.key.clone(),
                        parse_number(&item.label, trimmed, *integer)?,
                    );
                }
            }
            QuestionKind::Boolean(val) => {
                content.insert(item.key.clone(), Value::Bool(*val));
            }
        }
        if let Some(note) = item.trimmed_note() {
            let attached = if let Some(key) = &item.note_key {
                content.insert(key.clone(), Value::String(note.clone()));
                true
            } else if let QuestionKind::Text(_) = item.kind {
                let mut embedded = false;
                if let Some(Value::String(answer)) = content.get_mut(&item.key) {
                    answer.push_str(&t!(app::FORM_NOTE_EMBED, note = note));
                    embedded = true;
                }
                embedded
            } else if let Some(key) = &item.other_key
                && let Some(Value::String(answer)) = content.get_mut(key)
            {
                answer.push_str(&t!(app::FORM_NOTE_EMBED, note = note));
                true
            } else {
                false
            };
            if !attached {
                unattached_notes.push(acpc_protocol::elicitation::FormNote {
                    key: item.key.clone(),
                    note,
                });
            }
        }
    }
    Ok((content, unattached_notes))
}

fn parse_number(label: &str, trimmed: &str, integer: bool) -> Result<Value, String> {
    if integer {
        let parsed = trimmed
            .parse::<i64>()
            .map_err(|_| t!(app::FIELD_MUST_BE_INTEGER, label = label).into_owned())?;
        Ok(Value::Number(Number::from(parsed)))
    } else {
        let parsed = trimmed
            .parse::<f64>()
            .ok()
            .and_then(Number::from_f64)
            .ok_or_else(|| t!(app::FIELD_MUST_BE_NUMBER, label = label).into_owned())?;
        Ok(Value::Number(parsed))
    }
}
