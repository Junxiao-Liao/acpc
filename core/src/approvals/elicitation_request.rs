use serde_json::{Map, Value, json};

use crate::approvals::elicitation_form::ValidatedForm;

pub(crate) fn parse_form(params: &Value, native_id: &str) -> Result<ValidatedForm, ()> {
    let object = params.as_object().ok_or(())?;
    if object.contains_key("requestId")
        || object.keys().any(|key| {
            !matches!(
                key.as_str(),
                "sessionId" | "toolCallId" | "mode" | "message" | "requestedSchema" | "_meta"
            )
        })
    {
        return Err(());
    }
    if object.get("mode").and_then(Value::as_str) != Some("form")
        || object.get("sessionId").and_then(Value::as_str) != Some(native_id)
        || object
            .get("toolCallId")
            .is_some_and(|value| !value.is_null() && !value.is_string())
    {
        return Err(());
    }
    ValidatedForm::parse(
        object.get("message").ok_or(())?,
        object.get("requestedSchema").ok_or(())?,
    )
}

pub(crate) fn invalid_params(rpc_id: Value) -> Value {
    acpc_protocol::rpc::error(rpc_id, -32602, "Invalid params")
}

pub(crate) fn cancel_reply(rpc_id: Value) -> Value {
    acpc_protocol::rpc::result(rpc_id, json!({"action":"cancel"}))
}

pub(super) fn decision_reply(
    rpc_id: Value,
    action: &str,
    content: Option<Map<String, Value>>,
) -> Value {
    let mut result = json!({"action":action});
    if let Some(content) = content {
        result["content"] = Value::Object(content);
    }
    acpc_protocol::rpc::result(rpc_id, result)
}
