use super::{
    ANSWER_TOO_LONG, FIELD_INVALID, FIELD_NOT_NULL, FieldKind, FormField, HashSet,
    MAX_SAFE_BINARY64_INTEGER, MISSING_REQUIRED_FIELD, Map, QuestionPart, UNKNOWN_FIELD,
    ValidatedForm, Value, field_for_part, non_empty_string, t,
};
use acpc_protocol::elicitation::{ANSWER_LIMIT_BYTES, answer_bytes};

pub fn answer_too_long(content: &Map<String, Value>) -> Option<String> {
    let bytes = answer_bytes(content);
    (bytes > ANSWER_LIMIT_BYTES).then(|| {
        t!(
            ANSWER_TOO_LONG,
            size = bytes.div_ceil(1024),
            most = ANSWER_LIMIT_BYTES / 1024
        )
        .into_owned()
    })
}

impl ValidatedForm {
    pub(crate) fn valid_content(&self, content: &Map<String, Value>) -> bool {
        self.content_error(content).is_none()
    }

    pub(crate) fn content_error(&self, content: &Map<String, Value>) -> Option<(String, String)> {
        if let Some(problem) = answer_too_long(content) {
            return Some(("answer".to_owned(), problem));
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
                return Some((key.clone(), t!(UNKNOWN_FIELD, known = known).to_string()));
            }
        }
        for field in &self.fields {
            match content.get(&field.name) {
                None => {
                    if field.required {
                        let has_own_answer = self
                            .part_text(field, QuestionPart::OwnAnswer, content)
                            .is_some();
                        if !has_own_answer {
                            return Some((
                                field.name.clone(),
                                t!(MISSING_REQUIRED_FIELD).to_string(),
                            ));
                        }
                    }
                }
                Some(Value::Null) => {
                    return Some((field.name.clone(), t!(FIELD_NOT_NULL).to_string()));
                }
                Some(value) if !field.valid_value(value) => {
                    return Some((
                        field.name.clone(),
                        t!(FIELD_INVALID, expectation = field.expectation()).to_string(),
                    ));
                }
                Some(_) => {}
            }
        }
        None
    }

    pub(super) fn part_text(
        &self,
        question: &FormField,
        part: QuestionPart,
        content: &Map<String, Value>,
    ) -> Option<String> {
        field_for_part(&self.fields, question, part)
            .and_then(|field| non_empty_string(content, &field.name))
    }
}

impl FieldKind {
    pub(super) fn name(self) -> &'static str {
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
    pub(super) fn expectation(&self) -> String {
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

    pub(super) fn valid_value(&self, value: &Value) -> bool {
        match self.kind {
            FieldKind::String => {
                let Some(text) = value.as_str() else {
                    return false;
                };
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
