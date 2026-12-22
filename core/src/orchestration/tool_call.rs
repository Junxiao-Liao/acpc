use serde_json::Value;

use crate::orchestration::control::WorkerInvocation;

pub enum SubagentToolCall {
    Valid(WorkerInvocation),
    InvalidParams(String),
}

pub fn subagent_tool_call(params: &Value) -> SubagentToolCall {
    let Some(object) = params.as_object() else {
        return SubagentToolCall::InvalidParams("tools/call params must be an object".to_owned());
    };
    let Some(name) = object.get("name").and_then(Value::as_str) else {
        return SubagentToolCall::InvalidParams("tools/call requires a tool name".to_owned());
    };
    if !matches!(
        name,
        "delegate" | "resolve_subagent_review" | "cancel_subagent"
    ) {
        let bounded = name
            .chars()
            .filter(|character| !character.is_control())
            .take(80)
            .collect::<String>();
        return SubagentToolCall::InvalidParams(format!("Unknown tool: {bounded}"));
    }
    let arguments = object
        .get("arguments")
        .cloned()
        .unwrap_or_else(|| Value::Object(serde_json::Map::new()));
    if !arguments.is_object() {
        return SubagentToolCall::InvalidParams("tool arguments must be an object".to_owned());
    }
    match acpc_protocol::orchestration::parse_delegation_operation(name, &arguments) {
        Ok(operation) => SubagentToolCall::Valid(WorkerInvocation::from(operation)),
        Err(message) => SubagentToolCall::InvalidParams(message),
    }
}
