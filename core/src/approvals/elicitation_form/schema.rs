use super::{
    Choice, FieldKind, FormField, HashSet, MAX_OPTIONS, MAX_PROPERTIES, MAX_TEXT_CHARACTERS, Map,
    ValidatedForm, Value,
};

impl ValidatedForm {
    pub(crate) fn parse(message: &Value, schema: &Value) -> Result<Self, ()> {
        let raw_message = message.as_str().ok_or(())?;
        if raw_message.trim().is_empty() {
            return Err(());
        }
        let message = readable_text(raw_message);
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
}

#[derive(Default)]
struct FieldConstraints {
    choices: Vec<Choice>,
    string_minimum: Option<usize>,
    string_maximum: Option<usize>,
    number_minimum: Option<f64>,
    number_maximum: Option<f64>,
    items_minimum: Option<usize>,
    items_maximum: Option<usize>,
}

impl FieldConstraints {
    fn parse_string(&mut self, definition: &Map<String, Value>) -> Result<(), ()> {
        self.string_minimum = length_bound(definition.get("minLength"))?;
        self.string_maximum = length_bound(definition.get("maxLength"))?;
        if self
            .string_minimum
            .zip(self.string_maximum)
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
            self.choices = enum_choices(definition.get("enum").ok_or(())?)?;
        }
        if has_one_of {
            self.choices = titled_choices(definition.get("oneOf").ok_or(())?)?;
        }
        Ok(())
    }

    fn parse_number(&mut self, definition: &Map<String, Value>) -> Result<(), ()> {
        self.number_minimum = number_bound(definition.get("minimum"))?;
        self.number_maximum = number_bound(definition.get("maximum"))?;
        if self
            .number_minimum
            .zip(self.number_maximum)
            .is_some_and(|(minimum, maximum)| minimum > maximum)
        {
            return Err(());
        }
        Ok(())
    }

    fn parse_array(&mut self, definition: &Map<String, Value>) -> Result<(), ()> {
        self.items_minimum = length_bound(definition.get("minItems"))?;
        self.items_maximum = length_bound(definition.get("maxItems"))?;
        if self
            .items_minimum
            .zip(self.items_maximum)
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
                self.choices = enum_choices(items.get("enum").ok_or(())?)?;
            }
            None => {
                self.choices = titled_choices(items.get("anyOf").ok_or(())?)?;
            }
            Some(_) => return Err(()),
        }
        Ok(())
    }
}

fn parse_constraints(
    kind: FieldKind,
    definition: &Map<String, Value>,
) -> Result<FieldConstraints, ()> {
    let mut constraints = FieldConstraints::default();
    match kind {
        FieldKind::String => constraints.parse_string(definition)?,
        FieldKind::Integer | FieldKind::Number => constraints.parse_number(definition)?,
        FieldKind::Boolean => {}
        FieldKind::Array => constraints.parse_array(definition)?,
    }
    Ok(constraints)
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
    let title = optional_text(definition.get("title"));
    let description = optional_text(definition.get("description"));
    let constraints = parse_constraints(kind, definition)?;
    let mut field = FormField {
        name: name.to_owned(),
        kind,
        required,
        title,
        description,
        choices: constraints.choices,
        default: None,
        string_minimum: constraints.string_minimum,
        string_maximum: constraints.string_maximum,
        number_minimum: constraints.number_minimum,
        number_maximum: constraints.number_maximum,
        items_minimum: constraints.items_minimum,
        items_maximum: constraints.items_maximum,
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
            title: readable_line(value),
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
        let description = optional_text(object.get("description"));
        choices.push(Choice {
            value: value.to_owned(),
            title: readable_line(title),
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

fn optional_text(value: Option<&Value>) -> Option<String> {
    value
        .and_then(Value::as_str)
        .map(readable_text)
        .filter(|text| !text.is_empty())
}

fn readable_text(text: &str) -> String {
    let readable = text
        .chars()
        .map(|character| if character == '\t' { ' ' } else { character })
        .filter(|character| *character == '\n' || !character.is_control())
        .collect::<String>();
    shortened(readable.trim_matches('\n'))
}

pub(super) fn readable_line(text: &str) -> String {
    let words = text.split_whitespace().collect::<Vec<_>>().join(" ");
    shortened(&readable_text(&words))
}

fn shortened(text: &str) -> String {
    match text.char_indices().nth(MAX_TEXT_CHARACTERS) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text.to_owned(),
    }
}

fn valid_field_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.' | b'-'))
}
