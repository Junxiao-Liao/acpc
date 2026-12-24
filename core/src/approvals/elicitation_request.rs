use serde_json::{Map, Value, json};

use crate::approvals::elicitation_form::ValidatedForm;

pub(crate) fn parse_form(params: &Value, native_id: &str) -> Result<ValidatedForm, ()> {
    let object = params.as_object().ok_or(())?;
    if object.contains_key("requestId")
        || object.contains_key("url")
        || object.keys().any(|key| {
            !matches!(
                key.as_str(),
                "sessionId"
                    | "toolCallId"
                    | "elicitationId"
                    | "mode"
                    | "message"
                    | "requestedSchema"
                    | "_meta"
            )
        })
    {
        return Err(());
    }
    let mode_ok = match object.get("mode") {
        None | Some(Value::Null) => true,
        Some(value) => value.as_str() == Some("form"),
    };
    if !mode_ok
        || object.get("sessionId").and_then(Value::as_str) != Some(native_id)
        || object
            .get("toolCallId")
            .is_some_and(|value| !value.is_null() && !value.is_string())
        || object
            .get("elicitationId")
            .is_some_and(|value| !value.is_null() && !value.is_string())
    {
        return Err(());
    }
    ValidatedForm::parse(
        object.get("message").ok_or(())?,
        object.get("requestedSchema").ok_or(())?,
    )
}

pub(crate) fn invalid_params(rpc_id: &Value) -> Value {
    acpc_protocol::rpc::error(rpc_id, -32602, "Invalid params")
}

pub(crate) fn cancel_reply(rpc_id: &Value) -> Value {
    acpc_protocol::rpc::result(rpc_id, &json!({"action":"cancel"}))
}

pub(crate) fn cancel_reply_with_reason(rpc_id: &Value, reason: &str) -> Value {
    acpc_protocol::rpc::result(
        rpc_id,
        &json!({"action":"cancel","_meta":{"reason":reason}}),
    )
}

pub(crate) fn decision_reply(
    rpc_id: &Value,
    action: &str,
    content: Option<Map<String, Value>>,
) -> Value {
    let mut result = serde_json::Map::new();
    result.insert("action".to_owned(), json!(action));
    if let Some(content) = content {
        result.insert("content".to_owned(), Value::Object(content));
    }
    acpc_protocol::rpc::result(rpc_id, &Value::Object(result))
}
