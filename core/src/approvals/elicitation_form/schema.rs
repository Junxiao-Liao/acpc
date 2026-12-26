use super::{
    Choice, FieldKind, FormField, HashSet, MAX_FIELD_NAME_BYTES, MAX_OPTIONS, MAX_PROPERTIES,
    MAX_SCHEMA_BYTES, MAX_TEXT_CHARACTERS, Map, ValidatedForm, Value,
};

impl ValidatedForm {
    pub(crate) fn parse(message: &Value, schema: &Value) -> Result<Self, ()> {
        let message = readable_text(message.as_str().ok_or(())?);
        if message.trim().is_empty() {
            return Err(());
        }
        if serde_json::to_vec(schema).map_err(|_| ())?.len() > MAX_SCHEMA_BYTES {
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
        let required = object
            .get("required")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect::<HashSet<_>>();
        if properties.len() > MAX_PROPERTIES
            || required.iter().any(|name| !properties.contains_key(*name))
        {
            return Err(());
        }
        let fields = properties
            .iter()
            .filter_map(|(name, definition)| {
                let required = required.contains(name.as_str());
                match parse_field(name, definition, required) {
                    Err(()) if !required => None,
                    field => Some(field),
                }
            })
            .collect::<Result<Vec<_>, ()>>()?;
        if fields.is_empty() && !properties.is_empty() {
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
        self.choices = match (definition.get("oneOf"), definition.get("enum")) {
            (None, None) => Vec::new(),
            (titled, plain) => choices(titled, plain)?,
        };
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
        let titled = items.get("anyOf").or_else(|| items.get("oneOf"));
        self.choices = choices(titled, items.get("enum"))?;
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

fn parse_field(name: &str, definition: &Value, required: bool) -> Result<FormField, ()> {
    if !valid_field_name(name) {
        return Err(());
    }
    let definition = definition.as_object().ok_or(())?;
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

fn choices(titled: Option<&Value>, plain: Option<&Value>) -> Result<Vec<Choice>, ()> {
    let titled = choices_from(titled, titled_choice);
    let choices = if titled.is_empty() {
        choices_from(plain, plain_choice)
    } else {
        titled
    };
    if choices.is_empty() || choices.len() > MAX_OPTIONS {
        return Err(());
    }
    Ok(choices)
}

fn choices_from(values: Option<&Value>, choice: fn(&Value) -> Option<Choice>) -> Vec<Choice> {
    let mut known = HashSet::new();
    values
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(choice)
        .filter(|choice| known.insert(choice.value.clone()))
        .collect()
}

fn plain_choice(value: &Value) -> Option<Choice> {
    let value = value.as_str()?;
    Some(Choice {
        value: value.to_owned(),
        title: readable_line(value),
        description: None,
    })
}

fn titled_choice(option: &Value) -> Option<Choice> {
    let value = option.get("const").and_then(Value::as_str)?;
    let title = option
        .get("title")
        .and_then(Value::as_str)
        .filter(|text| !text.trim().is_empty())
        .unwrap_or(value);
    Some(Choice {
        value: value.to_owned(),
        title: readable_line(title),
        description: optional_text(option.get("description")),
    })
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

pub(crate) fn readable_line(text: &str) -> String {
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
    !name.trim().is_empty()
        && name.len() <= MAX_FIELD_NAME_BYTES
        && !name.chars().any(char::is_control)
}
