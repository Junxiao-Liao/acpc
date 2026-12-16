use acpc_core::approvals::{FormChoiceView, FormView};
use acpc_protocol::elicitation::ElicitationCard;
use serde_json::{Map, Number, Value};
use uuid::Uuid;

use crate::tui_app::text_input::TextInput;

#[derive(Clone)]
pub enum FormFieldKind {
    Text(TextInput),
    Number {
        text: TextInput,
        integer: bool,
    },
    Boolean(bool),
    Enum {
        options: Vec<FormChoiceView>,
        selected: usize,
    },
}

#[derive(Clone)]
pub struct FormField {
    pub key: String,
    pub label: String,
    pub required: bool,
    pub kind: FormFieldKind,
}

#[derive(Clone)]
pub struct FormState {
    pub decision_id: Uuid,
    pub message: String,
    pub fields: Vec<FormField>,
    pub selected: usize,
    pub raw_json: TextInput,
    pub use_raw_json: bool,
    pub error: String,
}

impl FormState {
    pub fn from_view(view: &FormView) -> Self {
        let mut needs_raw_json = false;
        let mut default_content = Map::new();
        let fields: Vec<FormField> = view
            .fields
            .iter()
            .map(|field| {
                let label = field.title.clone().unwrap_or_else(|| field.name.clone());
                if let Some(default) = &field.default {
                    default_content.insert(field.name.clone(), default.clone());
                }
                let kind = if field.kind == "string" && !field.choices.is_empty() {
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
                    FormFieldKind::Enum {
                        options: field.choices.clone(),
                        selected,
                    }
                } else {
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
                            needs_raw_json = true;
                            FormFieldKind::Text(TextInput::default())
                        }
                    }
                };
                FormField {
                    key: field.name.clone(),
                    label,
                    required: field.required,
                    kind,
                }
            })
            .collect();
        let use_raw_json = fields.is_empty() || needs_raw_json;
        let initial_raw = if default_content.is_empty() {
            "{}".to_owned()
        } else {
            serde_json::to_string(&Value::Object(default_content))
                .unwrap_or_else(|_| "{}".to_owned())
        };
        Self {
            decision_id: view.card.decision_id,
            message: view.card.message.clone(),
            fields,
            selected: 0,
            raw_json: TextInput::new(initial_raw),
            use_raw_json,
            error: String::new(),
        }
    }

    pub fn from_card(card: &ElicitationCard) -> Self {
        Self {
            decision_id: card.decision_id,
            message: card.message.clone(),
            fields: Vec::new(),
            selected: 0,
            raw_json: TextInput::new("{}"),
            use_raw_json: true,
            error: String::new(),
        }
    }

    pub fn build_answer(&self) -> Result<Map<String, Value>, String> {
        if self.use_raw_json {
            return serde_json::from_str::<Map<String, Value>>(self.raw_json.value())
                .map_err(|_| "Form answer must be a valid JSON object.".to_owned());
        }
        let mut content = Map::new();
        for field in &self.fields {
            match &field.kind {
                FormFieldKind::Text(value) => {
                    let value = value.value();
                    if value.is_empty() && !field.required {
                        continue;
                    }
                    if value.is_empty() && field.required {
                        return Err(format!("Field '{}' is required.", field.label));
                    }
                    content.insert(field.key.clone(), Value::String(value.to_owned()));
                }
                FormFieldKind::Number { text, integer } => {
                    let trimmed = text.value().trim();
                    if trimmed.is_empty() && !field.required {
                        continue;
                    }
                    if *integer {
                        let parsed = trimmed
                            .parse::<i64>()
                            .map_err(|_| format!("Field '{}' must be an integer.", field.label))?;
                        content.insert(field.key.clone(), Value::Number(Number::from(parsed)));
                    } else {
                        let parsed = trimmed
                            .parse::<f64>()
                            .ok()
                            .and_then(Number::from_f64)
                            .ok_or_else(|| format!("Field '{}' must be a number.", field.label))?;
                        content.insert(field.key.clone(), Value::Number(parsed));
                    }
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
}
