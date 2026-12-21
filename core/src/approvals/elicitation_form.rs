use std::collections::HashSet;

use acpc_protocol::elicitation::ElicitationCard;
use rust_i18n::t;
use serde::Serialize;
use serde_json::{Map, Value};

use super::strings::{
    ANSWER_RESPONSE_LIMIT, FIELD_INVALID, FIELD_NOT_NULL, MISSING_REQUIRED_FIELD, UNKNOWN_FIELD,
};
use crate::approvals::elicitation_companions::{
    is_companion_field, matching_companion, non_empty_string,
};

const MAX_PROPERTIES: usize = 64;
const MAX_OPTIONS: usize = 32;
const MAX_RESPONSE_BYTES: usize = 32 * 1024;
const MAX_STRING_BYTES: usize = 4096;
const MAX_SAFE_BINARY64_INTEGER: f64 = 9_007_199_254_740_991.0;

#[derive(Clone, Serialize)]
pub struct FormView {
    pub card: ElicitationCard,
    pub fields: Vec<FormFieldView>,
}

#[derive(Clone, Serialize)]
pub struct FormFieldView {
    pub name: String,
    pub kind: &'static str,
    pub required: bool,
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub options: Vec<String>,
    pub choices: Vec<FormChoiceView>,
    pub default: Option<Value>,
}

#[derive(Clone, Serialize)]
pub struct FormChoiceView {
    pub value: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

pub(crate) struct ValidatedForm {
    pub message: String,
    pub schema: Value,
    fields: Vec<FormField>,
}

pub(super) struct FormField {
    pub(super) name: String,
    pub(super) kind: FieldKind,
    pub(super) required: bool,
    pub(super) title: Option<String>,
    pub(super) description: Option<String>,
    pub(super) choices: Vec<Choice>,
    pub(super) default: Option<Value>,
    pub(super) string_minimum: Option<usize>,
    pub(super) string_maximum: Option<usize>,
    pub(super) number_minimum: Option<f64>,
    pub(super) number_maximum: Option<f64>,
    pub(super) items_minimum: Option<usize>,
    pub(super) items_maximum: Option<usize>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum FieldKind {
    String,
    Integer,
    Number,
    Boolean,
    Array,
}

pub(super) struct Choice {
    value: String,
    title: String,
    description: Option<String>,
}

impl ValidatedForm {
    pub(crate) fn parse(message: &Value, schema: &Value) -> Result<Self, ()> {
        let raw_message = message.as_str().ok_or(())?;
        if raw_message.trim().is_empty() {
            return Err(());
        }
        let message = sanitize_bounded(raw_message, 1000);
        if message.trim().is_empty() {
            return Err(());
        }
        if serde_json::to_vec(schema).map_err(|_| ())?.len() > 64 * 1024 {
            return Err(());
        }
        let object = schema.as_object().ok_or(())?;
        if object.get("type").and_then(Value::as_str) != Some("object") {
            return Err(());
        }
        let properties = object
            .get("properties")
            .and_then(Value::as_object)
            .ok_or(())?;
        if properties.len() > MAX_PROPERTIES {
            return Err(());
        }
        let mut required = HashSet::new();
        match object.get("required") {
            None | Some(Value::Null) => {}
            Some(value) => {
                for name in value.as_array().ok_or(())? {
                    let name = name.as_str().ok_or(())?;
                    if !required.insert(name.to_owned()) {
                        return Err(());
                    }
                }
            }
        }
        let mut fields = Vec::new();
        for (name, definition) in properties {
            if !valid_field_name(name) {
                return Err(());
            }
            let field = parse_field(
                name,
                definition.as_object().ok_or(())?,
                required.contains(name),
            )?;
            fields.push(field);
        }
        if required.iter().any(|name| {
            !fields
                .iter()
                .any(|field| field.name.as_str() == name.as_str())
        }) {
            return Err(());
        }
        Ok(Self {
            message,
            schema: schema.clone(),
            fields,
        })
    }

    pub(crate) fn view(&self, card: ElicitationCard) -> FormView {
        FormView {
            card,
            fields: self
                .fields
                .iter()
                .map(|field| FormFieldView {
                    name: field.name.clone(),
                    kind: field.kind.name(),
                    required: field.required,
                    title: field.title.clone(),
                    description: field.description.clone(),
                    options: field
                        .choices
                        .iter()
                        .map(|choice| {
                            if choice.title.as_str() == choice.value.as_str() {
                                choice.title.clone()
                            } else {
                                format!(
                                    "{} ({})",
                                    choice.title,
                                    sanitize_bounded(&choice.value, 160)
                                )
                            }
                        })
                        .collect(),
                    choices: field
                        .choices
                        .iter()
                        .map(|choice| FormChoiceView {
                            value: choice.value.clone(),
                            label: choice.title.clone(),
                            description: choice.description.clone(),
                        })
                        .collect(),
                    default: field.default.clone(),
                })
                .collect(),
        }
    }

    pub(crate) fn answer_summaries(
        &self,
        content: &Map<String, Value>,
        notes: Option<&[acpc_protocol::elicitation::FormNote]>,
    ) -> Vec<acpc_protocol::elicitation::QuestionAnswerSummary> {
        let mut summaries = Vec::new();
        for field in &self.fields {
            if is_companion_field(&self.fields, &field.name) {
                continue;
            }
            let other_text = matching_companion(&self.fields, &field.name, true)
                .and_then(|companion| non_empty_string(content, &companion.name));
            let note = matching_companion(&self.fields, &field.name, false)
                .and_then(|companion| non_empty_string(content, &companion.name))
                .or_else(|| {
                    notes.and_then(|notes| {
                        notes
                            .iter()
                            .find(|entry| entry.key == field.name)
                            .map(|entry| entry.note.clone())
                    })
                });
            let base_answer = content.get(&field.name).map(|value| match value {
                Value::String(text) => text.clone(),
                Value::Array(items) => items
                    .iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join(", "),
                other => serde_json::to_string(other).unwrap_or_default(),
            });
            let answer = match (base_answer, other_text) {
                (Some(base), Some(other)) if base.trim().is_empty() => Some(other),
                (Some(base), Some(other)) => Some(format!("{base}, {other}")),
                (Some(base), None) => Some(base),
                (None, Some(other)) => Some(other),
                (None, None) => None,
            };
            let Some(answer) = answer else {
                continue;
            };
            summaries.push(acpc_protocol::elicitation::QuestionAnswerSummary {
                question: field.title.clone().unwrap_or_else(|| field.name.clone()),
                answer,
                note,
            });
        }
        summaries
    }

    pub(crate) fn valid_content(&self, content: &Map<String, Value>) -> bool {
        self.content_error(content).is_none()
    }

    pub(crate) fn content_error(&self, content: &Map<String, Value>) -> Option<String> {
        let serialized = serde_json::to_vec(content).ok()?;
        if serialized.len() > MAX_RESPONSE_BYTES {
            return Some(t!(ANSWER_RESPONSE_LIMIT, max = MAX_RESPONSE_BYTES).to_string());
        }
        for key in content.keys() {
            if !self
                .fields
                .iter()
                .any(|field| field.name.as_str() == key.as_str())
            {
                let known = self
                    .fields
                    .iter()
                    .map(|field| field.name.as_str())
                    .collect::<Vec<_>>()
                    .join(", ");
                return Some(t!(UNKNOWN_FIELD, key = key.as_str(), known = known).to_string());
            }
        }
        for field in &self.fields {
            match content.get(&field.name) {
                None => {
                    if field.required {
                        let satisfied_by_other = !field.choices.is_empty()
                            && matching_companion(&self.fields, &field.name, true).is_some_and(
                                |companion| non_empty_string(content, &companion.name).is_some(),
                            );
                        if !satisfied_by_other {
                            return Some(
                                t!(MISSING_REQUIRED_FIELD, field = field.name.as_str()).to_string(),
                            );
                        }
                    }
                }
                Some(Value::Null) => {
                    return Some(t!(FIELD_NOT_NULL, field = field.name.as_str()).to_string());
                }
                Some(value) if !field.valid_value(value) => {
                    return Some(
                        t!(
                            FIELD_INVALID,
                            field = field.name.as_str(),
                            expectation = field.expectation()
                        )
                        .to_string(),
                    );
                }
                Some(_) => {}
            }
        }
        None
    }
}

impl FieldKind {
    fn name(self) -> &'static str {
        match self {
            Self::String => "string",
            Self::Integer => "integer",
            Self::Number => "number",
            Self::Boolean => "boolean",
            Self::Array => "array",
        }
    }
}

impl FormField {
    fn expectation(&self) -> String {
        let kind = self.kind.name();
        if self.choices.is_empty() {
            return kind.to_owned();
        }
        let options = self
            .choices
            .iter()
            .map(|choice| choice.value.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        match self.kind {
            FieldKind::Array => format!("{kind} of: {options}"),
            _ => format!("{kind}, one of: {options}"),
        }
    }

    fn valid_value(&self, value: &Value) -> bool {
        match self.kind {
            FieldKind::String => {
                let Some(text) = value.as_str() else {
                    return false;
                };
                if text.len() > MAX_STRING_BYTES {
                    return false;
                }
                let length = text.chars().count();
                if self.string_minimum.is_some_and(|minimum| length < minimum)
                    || self.string_maximum.is_some_and(|maximum| length > maximum)
                {
                    return false;
                }
                self.choices.is_empty()
                    || self
                        .choices
                        .iter()
                        .any(|choice| choice.value.as_str() == text)
            }
            FieldKind::Integer => {
                let Some(number) = numeric(value).filter(|number| {
                    number.fract() == 0.0 && number.abs() <= MAX_SAFE_BINARY64_INTEGER
                }) else {
                    return false;
                };
                numeric_bounds(number, self.number_minimum, self.number_maximum)
            }
            FieldKind::Number => {
                let Some(number) = numeric(value) else {
                    return false;
                };
                numeric_bounds(number, self.number_minimum, self.number_maximum)
            }
            FieldKind::Boolean => value.is_boolean(),
            FieldKind::Array => {
                let Some(items) = value.as_array() else {
                    return false;
                };
                if self
                    .items_minimum
                    .is_some_and(|minimum| items.len() < minimum)
                    || self
                        .items_maximum
                        .is_some_and(|maximum| items.len() > maximum)
                {
                    return false;
                }
                let mut selected = HashSet::new();
                items.iter().all(|item| {
                    let Some(text) = item.as_str() else {
                        return false;
                    };
                    selected.insert(text)
                        && self
                            .choices
                            .iter()
                            .any(|choice| choice.value.as_str() == text)
                })
            }
        }
    }
}

fn parse_field(
    name: &str,
    definition: &Map<String, Value>,
    required: bool,
) -> Result<FormField, ()> {
    let kind = match definition.get("type").and_then(Value::as_str) {
        Some("string") => FieldKind::String,
        Some("integer") => FieldKind::Integer,
        Some("number") => FieldKind::Number,
        Some("boolean") => FieldKind::Boolean,
        Some("array") => FieldKind::Array,
        _ => return Err(()),
    };
    let title = optional_text(definition.get("title"), 400);
    let description = optional_text(definition.get("description"), 400);
    let mut choices = Vec::new();
    let mut string_minimum = None;
    let mut string_maximum = None;
    let mut number_minimum = None;
    let mut number_maximum = None;
    let mut items_minimum = None;
    let mut items_maximum = None;
    match kind {
        FieldKind::String => {
            string_minimum = length_bound(definition.get("minLength"))?;
            string_maximum = length_bound(definition.get("maxLength"))?;
            if string_minimum
                .zip(string_maximum)
                .is_some_and(|(minimum, maximum)| minimum > maximum)
            {
                return Err(());
            }
            let has_enum = definition.contains_key("enum");
            let has_one_of = definition.contains_key("oneOf");
            if has_enum && has_one_of {
                return Err(());
            }
            if has_enum {
                choices = enum_choices(definition.get("enum").ok_or(())?)?;
            }
            if has_one_of {
                choices = titled_choices(definition.get("oneOf").ok_or(())?)?;
            }
        }
        FieldKind::Integer | FieldKind::Number => {
            number_minimum = number_bound(definition.get("minimum"))?;
            number_maximum = number_bound(definition.get("maximum"))?;
            if number_minimum
                .zip(number_maximum)
                .is_some_and(|(minimum, maximum)| minimum > maximum)
            {
                return Err(());
            }
        }
        FieldKind::Boolean => {}
        FieldKind::Array => {
            items_minimum = length_bound(definition.get("minItems"))?;
            items_maximum = length_bound(definition.get("maxItems"))?;
            if items_minimum
                .zip(items_maximum)
                .is_some_and(|(minimum, maximum)| minimum > maximum)
            {
                return Err(());
            }
            let items = definition
                .get("items")
                .and_then(Value::as_object)
                .ok_or(())?;
            match items.get("type").and_then(Value::as_str) {
                Some("string") => {
                    if items.contains_key("anyOf") {
                        return Err(());
                    }
                    choices = enum_choices(items.get("enum").ok_or(())?)?;
                }
                None => {
                    choices = titled_choices(items.get("anyOf").ok_or(())?)?;
                }
                Some(_) => return Err(()),
            }
        }
    }
    let mut field = FormField {
        name: name.to_owned(),
        kind,
        required,
        title,
        description,
        choices,
        default: None,
        string_minimum,
        string_maximum,
        number_minimum,
        number_maximum,
        items_minimum,
        items_maximum,
    };
    field.default = definition
        .get("default")
        .filter(|value| !value.is_null())
        .and_then(|value| safe_default(&field, value));
    Ok(field)
}

fn safe_default(field: &FormField, value: &Value) -> Option<Value> {
    if let Some(text) = value.as_str()
        && text.chars().any(char::is_control)
    {
        return None;
    }
    field.valid_value(value).then(|| value.clone())
}

fn enum_choices(value: &Value) -> Result<Vec<Choice>, ()> {
    let values = value.as_array().ok_or(())?;
    if values.is_empty() || values.len() > MAX_OPTIONS {
        return Err(());
    }
    let mut unique = HashSet::new();
    let mut choices = Vec::new();
    for value in values {
        let value = value.as_str().ok_or(())?;
        if !unique.insert(value.to_owned()) {
            return Err(());
        }
        choices.push(Choice {
            value: value.to_owned(),
            title: sanitize_bounded(value, 300),
            description: None,
        });
    }
    Ok(choices)
}

fn titled_choices(value: &Value) -> Result<Vec<Choice>, ()> {
    let values = value.as_array().ok_or(())?;
    if values.is_empty() || values.len() > MAX_OPTIONS {
        return Err(());
    }
    let mut unique = HashSet::new();
    let mut choices = Vec::new();
    for value in values {
        let object = value.as_object().ok_or(())?;
        let value = object.get("const").and_then(Value::as_str).ok_or(())?;
        let title = object
            .get("title")
            .and_then(Value::as_str)
            .filter(|text| !text.trim().is_empty())
            .unwrap_or(value);
        if title.trim().is_empty() || !unique.insert(value.to_owned()) {
            return Err(());
        }
        let description = optional_text(object.get("description"), 400);
        choices.push(Choice {
            value: value.to_owned(),
            title: sanitize_bounded(title, 300),
            description,
        });
    }
    Ok(choices)
}

fn length_bound(value: Option<&Value>) -> Result<Option<usize>, ()> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(value) => {
            let value = value.as_u64().ok_or(())?;
            Ok(Some(usize::try_from(value).map_err(|_| ())?))
        }
    }
}

fn number_bound(value: Option<&Value>) -> Result<Option<f64>, ()> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(value) => {
            let value = value.as_f64().ok_or(())?;
            if value.is_finite() {
                Ok(Some(value))
            } else {
                Err(())
            }
        }
    }
}

fn numeric(value: &Value) -> Option<f64> {
    if let Some(integer) = value.as_i64()
        && integer.unsigned_abs() > MAX_SAFE_BINARY64_INTEGER as u64
    {
        return None;
    }
    if let Some(integer) = value.as_u64()
        && integer > MAX_SAFE_BINARY64_INTEGER as u64
    {
        return None;
    }
    value.as_f64().filter(|number| number.is_finite())
}

fn numeric_bounds(value: f64, minimum: Option<f64>, maximum: Option<f64>) -> bool {
    minimum.is_none_or(|minimum| value >= minimum) && maximum.is_none_or(|maximum| value <= maximum)
}

fn optional_text(value: Option<&Value>, limit: usize) -> Option<String> {
    value
        .and_then(Value::as_str)
        .map(|text| sanitize_bounded(text, limit))
        .filter(|text| !text.is_empty())
}

fn sanitize_bounded(text: &str, limit: usize) -> String {
    text.chars()
        .filter(|character| !character.is_control())
        .take(limit)
        .collect()
}

fn valid_field_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.' | b'-'))
}
