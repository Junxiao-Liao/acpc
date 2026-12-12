use acpc_core::approvals::FormView;
use acpc_protocol::elicitation::ElicitationCard;
use serde_json::{Map, Number, Value};
use uuid::Uuid;

#[derive(Clone)]
pub enum FormFieldKind {
    Text(String),
    Number {
        text: String,
        integer: bool,
    },
    Boolean(bool),
    Enum {
        options: Vec<String>,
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
    pub raw_json: String,
    pub use_raw_json: bool,
}

impl FormState {
    pub fn from_view(view: &FormView) -> Self {
        let fields: Vec<FormField> = view
            .fields
            .iter()
            .map(|field| {
                let label = field.title.clone().unwrap_or_else(|| field.name.clone());
                let kind = if !field.options.is_empty() {
                    FormFieldKind::Enum {
                        options: field.options.clone(),
                        selected: 0,
                    }
                } else {
                    match field.kind {
                        "boolean" => FormFieldKind::Boolean(false),
                        "integer" => FormFieldKind::Number {
                            text: String::new(),
                            integer: true,
                        },
                        "number" => FormFieldKind::Number {
                            text: String::new(),
                            integer: false,
                        },
                        _ => FormFieldKind::Text(String::new()),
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
        let use_raw_json = fields.is_empty();
        Self {
            decision_id: view.card.decision_id,
            message: view.card.message.clone(),
            fields,
            selected: 0,
            raw_json: "{}".to_owned(),
            use_raw_json,
        }
    }

    pub fn from_card(card: &ElicitationCard) -> Self {
        Self {
            decision_id: card.decision_id,
            message: card.message.clone(),
            fields: Vec::new(),
            selected: 0,
            raw_json: "{}".to_owned(),
            use_raw_json: true,
        }
    }

    pub fn build_answer(&self) -> Result<Map<String, Value>, String> {
        if self.use_raw_json {
            return serde_json::from_str::<Map<String, Value>>(&self.raw_json)
                .map_err(|_| "Form answer must be a valid JSON object.".to_owned());
        }
        let mut content = Map::new();
        for field in &self.fields {
            match &field.kind {
                FormFieldKind::Text(value) => {
                    if value.is_empty() && !field.required {
                        continue;
                    }
                    if value.is_empty() && field.required {
                        return Err(format!("Field '{}' is required.", field.label));
                    }
                    content.insert(field.key.clone(), Value::String(value.clone()));
                }
                FormFieldKind::Number { text, integer } => {
                    let trimmed = text.trim();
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
                        content.insert(field.key.clone(), Value::String(choice.clone()));
                    }
                }
            }
        }
        Ok(content)
    }
}
