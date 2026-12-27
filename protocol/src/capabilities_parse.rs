use std::collections::BTreeSet;

use serde_json::{Value, json};

use crate::capabilities::{
    SessionCommand, SessionConfigChoice, SessionConfigOption, SessionConfigOptionKind,
    SessionControls,
};

impl SessionControls {
    pub fn offer_only(&mut self, models: BTreeSet<String>) {
        self.offered_models = Some(models);
        self.keep_offered_models();
    }

    pub fn offers_model(&self, model: &str) -> bool {
        self.offered_models
            .as_ref()
            .is_none_or(|offered| offered.contains(model))
    }

    pub(crate) fn keep_offered_models(&mut self) {
        let Some(offered) = &self.offered_models else {
            return;
        };
        self.models.retain(|model| offered.contains(&model.id));
        let is_model_option = |option: &&mut SessionConfigOption| {
            self.model_config_id.as_deref() == Some(option.id.as_str())
        };
        if let Some(option) = self.config_options.iter_mut().find(is_model_option)
            && let SessionConfigOptionKind::Select { options, .. } = &mut option.kind
        {
            options.retain(|choice| offered.contains(&choice.value));
        }
    }

    pub fn to_update(&self) -> Value {
        let models: Vec<Value> = self
            .models
            .iter()
            .map(|model| json!({"modelId": model.id, "name": model.name, "description": model.description}))
            .collect();
        json!({
            "sessionUpdate": "config_option_update",
            "models": {"availableModels": models, "currentModelId": self.current_model},
            "configOptions": self.config_options.iter().map(config_option_value).collect::<Vec<_>>(),
        })
    }
}

fn config_option_value(option: &SessionConfigOption) -> Value {
    let (kind, current, choices) = match &option.kind {
        SessionConfigOptionKind::Select {
            current_value,
            options,
        } => ("select", json!(current_value), json!(options)),
        SessionConfigOptionKind::Boolean { current_value } => {
            ("boolean", json!(current_value), Value::Null)
        }
    };
    json!({
        "id": option.id,
        "name": option.name,
        "description": option.description,
        "category": option.category,
        "type": kind,
        "currentValue": current,
        "options": choices,
    })
}

pub(crate) fn parse_config_option(item: &Value) -> Option<SessionConfigOption> {
    let id = item
        .get("configId")
        .or_else(|| item.get("id"))
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())?;
    let name = item
        .get("name")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .unwrap_or(id);
    let description = item
        .get("description")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    let category = item
        .get("category")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    let declared_type = item.get("type").and_then(Value::as_str).unwrap_or("");
    let current = item.get("currentValue");
    let has_options = item.get("options").and_then(Value::as_array).is_some();
    let kind = if declared_type == "boolean" || current.is_some_and(Value::is_boolean) {
        current
            .and_then(Value::as_bool)
            .map(|current_value| SessionConfigOptionKind::Boolean { current_value })?
    } else if declared_type == "select" || declared_type.is_empty() || has_options {
        let mut choices = Vec::new();
        if let Some(raw_options) = item.get("options").and_then(Value::as_array) {
            collect_config_choices(raw_options, None, &mut choices);
        }
        let current_value = match current {
            Some(Value::String(value)) => value.clone(),
            _ => choices.first().map(|choice| choice.value.clone())?,
        };
        SessionConfigOptionKind::Select {
            current_value,
            options: choices,
        }
    } else {
        return None;
    };
    Some(SessionConfigOption {
        id: id.to_owned(),
        name: name.to_owned(),
        description,
        category,
        kind,
    })
}

pub(crate) fn collect_config_choices(
    items: &[Value],
    inherited_group: Option<&str>,
    out: &mut Vec<SessionConfigChoice>,
) {
    for item in items {
        let own_group = item
            .get("groupId")
            .or_else(|| item.get("group"))
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .or_else(|| {
                item.get("name")
                    .and_then(Value::as_str)
                    .filter(|value| !value.is_empty() && item.get("options").is_some())
            });
        let group = own_group.or(inherited_group);
        if let Some(nested) = item.get("options").and_then(Value::as_array) {
            collect_config_choices(nested, group, out);
            continue;
        }
        let Some(value) = item
            .get("value")
            .or_else(|| item.get("modelId"))
            .or_else(|| item.get("id"))
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
        else {
            continue;
        };
        if out.iter().any(|existing| existing.value == value) {
            continue;
        }
        let name = item
            .get("name")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .unwrap_or(value);
        let description = item
            .get("description")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .map(str::to_owned);
        out.push(SessionConfigChoice {
            value: value.to_owned(),
            name: name.to_owned(),
            description,
            group: group.map(str::to_owned),
        });
    }
}

pub(crate) fn parse_commands(items: &[Value]) -> Vec<SessionCommand> {
    let mut commands = Vec::new();
    for item in items {
        let Some(name) = item
            .get("name")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
        else {
            continue;
        };
        let description = item
            .get("description")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .map(str::to_owned);
        let input_hint = item
            .get("input")
            .and_then(|value| value.get("hint"))
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .map(str::to_owned);
        commands.push(SessionCommand {
            name: name.trim_start_matches('/').to_owned(),
            description,
            input_hint,
        });
    }
    commands
}
