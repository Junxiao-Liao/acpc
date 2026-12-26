use rust_i18n::t;
use serde_json::{Map, Value, json};

use super::strings::UNREPRESENTABLE_REQUEST;
use crate::approvals::elicitation_form::{ValidatedForm, readable_line};

pub(crate) fn parse_form(params: &Value, native_id: &str) -> Result<ValidatedForm, ()> {
    let object = params.as_object().ok_or(())?;
    let is_form = object
        .get("mode")
        .is_none_or(|mode| mode.is_null() || mode.as_str() == Some("form"));
    if !is_form || object.contains_key("url") || !asks_in_session(params, native_id) {
        return Err(());
    }
    ValidatedForm::parse(
        object.get("message").ok_or(())?,
        object.get("requestedSchema").ok_or(())?,
    )
}

pub(crate) fn form_title(params: &Value, native_id: &str) -> Option<String> {
    let text_at = |pointer: &str| {
        params
            .pointer(pointer)
            .and_then(Value::as_str)
            .map(readable_line)
            .filter(|text| !text.is_empty())
    };
    let title = || {
        text_at("/requestedSchema/title")
            .or_else(|| text_at("/message"))
            .unwrap_or_else(|| t!(UNREPRESENTABLE_REQUEST).into_owned())
    };
    asks_in_session(params, native_id).then(title)
}

fn asks_in_session(params: &Value, native_id: &str) -> bool {
    params.get("requestId").is_none()
        && params.get("sessionId").and_then(Value::as_str) == Some(native_id)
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
