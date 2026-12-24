use std::collections::HashSet;

use acpc_core::approvals::FormFieldView;
use serde_json::{Map, Number, Value};

use rust_i18n::t;

use crate::strings::app;
use crate::tui_app::form_state::{
    FormField, FormFieldKind, QuestionFocus, QuestionForm, QuestionItem, QuestionKind,
};
use crate::tui_app::text_input::TextInput;

pub fn build_compact_kind(field: &FormFieldView, needs_raw_json: &mut bool) -> FormFieldKind {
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
            .map(|items| items.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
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
            text: TextInput::new(
                field
                    .default
                    .as_ref()
                    .map(Value::to_string)
                    .unwrap_or_default(),
            ),
            integer: true,
        },
        "number" => FormFieldKind::Number {
            text: TextInput::new(
                field
                    .default
                    .as_ref()
                    .map(Value::to_string)
                    .unwrap_or_default(),
            ),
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

pub fn should_use_question_layout(fields: &[FormFieldView]) -> bool {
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
    fields.len() == 1 && !fields[0].choices.is_empty()
}

fn companion_names(base: &str) -> (Vec<String>, Vec<String>) {
    if base == "answer" {
        (
            vec!["other".to_owned(), "custom".to_owned()],
            vec!["note".to_owned()],
        )
    } else {
        (
            vec![format!("{base}_other"), format!("{base}_custom")],
            vec![format!("{base}_note")],
        )
    }
}

pub fn build_question_form(fields: &[FormFieldView]) -> QuestionForm {
    let mut companion_indexes = HashSet::new();
    for (base_idx, base) in fields.iter().enumerate() {
        let (other_candidates, note_candidates) = companion_names(&base.name);
        for (candidate_idx, candidate) in fields.iter().enumerate() {
            if candidate_idx == base_idx
                || candidate.kind != "string"
                || !candidate.choices.is_empty()
            {
                continue;
            }
            if other_candidates
                .iter()
                .chain(note_candidates.iter())
                .any(|name| name == &candidate.name)
            {
                companion_indexes.insert(candidate_idx);
            }
        }
    }
    let mut consumed = HashSet::new();
    let mut items = Vec::new();
    for (idx, field) in fields.iter().enumerate() {
        if consumed.contains(&idx) || companion_indexes.contains(&idx) {
            continue;
        }
        let (other_candidates, note_candidates) = companion_names(&field.name);
        let mut other_key = None;
        let mut other_default = String::new();
        let mut note_key = None;
        let mut note_default = String::new();
        for (j, candidate) in fields.iter().enumerate() {
            if j == idx
                || consumed.contains(&j)
                || candidate.kind != "string"
                || !candidate.choices.is_empty()
            {
                continue;
            }
            if other_key.is_none() && other_candidates.iter().any(|name| name == &candidate.name) {
                consumed.insert(j);
                other_key = Some(candidate.name.clone());
                other_default = candidate
                    .default
                    .as_ref()
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned();
            } else if note_key.is_none()
                && note_candidates.iter().any(|name| name == &candidate.name)
            {
                consumed.insert(j);
                note_key = Some(candidate.name.clone());
                note_default = candidate
                    .default
                    .as_ref()
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned();
            }
        }
        let kind = if field.kind == "array" && !field.choices.is_empty() {
            let defaults: HashSet<&str> = field
                .default
                .as_ref()
                .and_then(Value::as_array)
                .map(|vals| vals.iter().filter_map(Value::as_str).collect())
                .unwrap_or_default();
            let checked = field
                .choices
                .iter()
                .map(|c| defaults.contains(c.value.as_str()))
                .collect();
            QuestionKind::MultiChoice {
                options: field.choices.clone(),
                checked,
            }
        } else if field.kind == "string" && !field.choices.is_empty() {
            let chosen = field
                .default
                .as_ref()
                .and_then(Value::as_str)
                .and_then(|val| field.choices.iter().position(|c| c.value == val));
            QuestionKind::SingleChoice {
                options: field.choices.clone(),
                chosen,
            }
        } else if field.kind == "boolean" {
            QuestionKind::Boolean(
                field
                    .default
                    .as_ref()
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
            )
        } else if field.kind == "integer" || field.kind == "number" {
            QuestionKind::Number {
                text: TextInput::new(
                    field
                        .default
                        .as_ref()
                        .map(Value::to_string)
                        .unwrap_or_default(),
                ),
                integer: field.kind == "integer",
            }
        } else {
            QuestionKind::Text(TextInput::new(
                field
                    .default
                    .as_ref()
                    .and_then(Value::as_str)
                    .unwrap_or_default(),
            ))
        };
        let cursor = match &kind {
            QuestionKind::SingleChoice {
                chosen: Some(c), ..
            } => *c,
            _ => 0,
        };
        items.push(QuestionItem {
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
        });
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

pub fn build_compact_answer(fields: &[FormField]) -> Result<Map<String, Value>, String> {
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

pub fn build_question_answer(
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
