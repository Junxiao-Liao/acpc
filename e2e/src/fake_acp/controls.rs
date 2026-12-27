use std::sync::Arc;

use serde_json::{Value, json};

use crate::fake_acp_runtime::Shared;

fn fake_select_options(options: &[crate::fake_acp_spec::FakeOptionSpec]) -> Vec<Value> {
    options
        .iter()
        .map(|option| {
            let mut row = json!({"value": option.value, "name": option.name});
            if let Some(description) = option.description.as_deref() {
                row["description"] = json!(description);
            }
            if let Some(group) = option.group.as_deref() {
                row["group"] = json!(group);
            }
            row
        })
        .collect()
}

fn effort_options_for(shared: &Shared, model: &str) -> Vec<crate::fake_acp_spec::FakeOptionSpec> {
    shared
        .scenario
        .controls
        .model_effort_options
        .get(model)
        .cloned()
        .unwrap_or_else(|| shared.scenario.controls.effort_options.clone())
}

pub(crate) fn fake_config_options(shared: &Shared) -> Vec<Value> {
    let runtime = shared
        .control_state
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone();
    let mut options = Vec::new();
    if !shared.scenario.controls.models.is_empty() {
        options.push(json!({
            "configId": "model",
            "name": "Model",
            "category": "model",
            "type": "select",
            "currentValue": runtime.current_model,
            "options": shared.scenario.controls.models.iter().map(|model| {
                let mut row = json!({"value": model.id, "name": model.name});
                if let Some(description) = model.description.as_deref() {
                    row["description"] = json!(description);
                }
                row
            }).collect::<Vec<_>>(),
        }));
    }
    let efforts = effort_options_for(shared, &runtime.current_model);
    if !efforts.is_empty() {
        options.push(json!({
            "configId": "effort",
            "name": "Effort",
            "category": "thought_level",
            "type": "select",
            "currentValue": runtime.current_effort,
            "options": fake_select_options(&efforts),
        }));
    }
    if !shared.scenario.controls.modes.is_empty() {
        options.push(json!({
            "configId": "mode",
            "name": "Mode",
            "category": "mode",
            "type": "select",
            "currentValue": runtime.current_mode,
            "options": fake_select_options(&shared.scenario.controls.modes),
        }));
    }
    options.extend(shared.scenario.controls.booleans.iter().map(|(id, value)| {
        json!({
            "configId": id, "name": id, "type":"boolean", "currentValue":value,
        })
    }));

    options
}

pub(crate) fn session_result_fields(shared: &Shared) -> Value {
    let runtime = shared
        .control_state
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone();
    let mut result = json!({});
    if !shared.scenario.controls.models.is_empty() {
        result["models"] = json!({
            "currentModelId": runtime.current_model,
            "availableModels": shared.scenario.controls.models.iter().map(|model| {
                let mut row = json!({"modelId": model.id, "name": model.name});
                if let Some(description) = model.description.as_deref() {
                    row["description"] = json!(description);
                }
                row
            }).collect::<Vec<_>>(),
        });
    }
    let config_options = fake_config_options(shared);
    if !config_options.is_empty() {
        result["configOptions"] = json!(config_options);
    }
    let controls = &shared.scenario.controls;
    if !controls.available_commands.is_empty() && controls.announce_commands_after_ms.is_none() {
        result["availableCommands"] = json!(shared.scenario.controls.available_commands);
    }
    result
}

pub(crate) fn handle_set_model(shared: &Arc<Shared>, id: Option<Value>, params: &Value) {
    let model = params.get("modelId").and_then(Value::as_str).unwrap_or("");
    if shared.scenario.record_config_options {
        shared.record("set_config", &json!({"config":"model","value":model}));
    }
    if !shared.scenario.controls.models.is_empty()
        && refuse_unknown_model(shared, id.as_ref(), model)
    {
        return;
    }
    {
        let mut runtime = shared
            .control_state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        model.clone_into(&mut runtime.current_model);
        let efforts = effort_options_for(shared, &runtime.current_model);
        if let Some(first) = efforts.first()
            && !efforts
                .iter()
                .any(|option| option.value == runtime.current_effort)
        {
            runtime.current_effort.clone_from(&first.value);
        }
    }
    if let Some(id) = id {
        shared.send(json!({"jsonrpc":"2.0","id":id,"result":{}}));
    }
}

fn refuse_unknown_model(shared: &Arc<Shared>, id: Option<&Value>, model: &str) -> bool {
    let controls = &shared.scenario.controls;
    if controls.takes_unlisted_models || controls.models.iter().any(|entry| entry.id == model) {
        return false;
    }
    shared.violation(format!("unknown model requested: {model}"));
    if let Some(id) = id {
        shared.send(json!({
            "jsonrpc":"2.0",
            "id":id,
            "error":{"code":-32602,"message":format!("unknown model {model}")},
        }));
    }
    true
}

pub(crate) fn handle_set_config_option(shared: &Arc<Shared>, id: Option<Value>, params: &Value) {
    let config_id = params
        .get("configId")
        .or_else(|| params.get("id"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let value = params
        .get("value")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    if shared.scenario.record_config_options {
        shared.record("set_config", &json!({"config": config_id, "value": value}));
    }
    if config_id == "model" && refuse_unknown_model(shared, id.as_ref(), &value) {
        return;
    }
    {
        let mut runtime = shared
            .control_state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        match config_id.as_str() {
            "model" => {
                runtime.current_model = value;
                let efforts = effort_options_for(shared, &runtime.current_model);
                if let Some(first) = efforts.first()
                    && !efforts
                        .iter()
                        .any(|option| option.value == runtime.current_effort)
                {
                    runtime.current_effort.clone_from(&first.value);
                }
            }
            "effort" => {
                let efforts = effort_options_for(shared, &runtime.current_model);
                if !efforts.iter().any(|option| option.value == value) {
                    shared.violation(format!("unknown effort requested: {value}"));
                }
                runtime.current_effort = value;
            }
            "mode" => {
                if !shared
                    .scenario
                    .controls
                    .modes
                    .iter()
                    .any(|entry| entry.value == value)
                {
                    shared.violation(format!("unknown mode requested: {value}"));
                }
                runtime.current_mode = value;
            }
            other => shared.violation(format!("unknown config option requested: {other}")),
        }
    }
    if let Some(id) = id {
        shared.send(json!({
            "jsonrpc":"2.0",
            "id":id,
            "result":{"configOptions": fake_config_options(shared)},
        }));
    }
}

pub(crate) fn handle_set_mode(shared: &Arc<Shared>, id: Option<Value>, params: &Value) {
    let mode = params.get("modeId").and_then(Value::as_str).unwrap_or("");
    if shared.scenario.record_config_options {
        shared.record("set_config", &json!({"config":"mode","value":mode}));
    }
    if !shared.scenario.controls.modes.is_empty()
        && !shared
            .scenario
            .controls
            .modes
            .iter()
            .any(|entry| entry.value == mode)
    {
        shared.violation(format!("unknown mode requested: {mode}"));
    }
    mode.clone_into(
        &mut shared
            .control_state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .current_mode,
    );
    if let Some(id) = id {
        shared.send(json!({"jsonrpc":"2.0","id":id,"result":{}}));
    }
}
