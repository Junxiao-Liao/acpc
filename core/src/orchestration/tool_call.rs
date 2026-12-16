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
    let valid_keys = match name {
        "spawn_subagent" | "send_subagent" => 2,
        "cancel_subagent" => 1,
        _ => {
            let name = name
                .chars()
                .filter(|character| !character.is_control())
                .take(80)
                .collect::<String>();
            return SubagentToolCall::InvalidParams(format!("Unknown tool: {name}"));
        }
    };
    let Some(arguments) = object.get("arguments").and_then(Value::as_object) else {
        return SubagentToolCall::InvalidParams("tool arguments must be an object".to_owned());
    };
    if arguments.len() != valid_keys
        || !arguments.get("worker").is_some_and(Value::is_string)
        || (valid_keys == 2 && !arguments.get("task").is_some_and(Value::is_string))
    {
        return SubagentToolCall::InvalidParams("invalid subagent tool arguments".to_owned());
    }
    let worker = arguments
        .get("worker")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let task = arguments
        .get("task")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let invocation = match name {
        "spawn_subagent" => task.map(|task| WorkerInvocation::Spawn { worker, task }),
        "send_subagent" => task.map(|task| WorkerInvocation::Send { worker, task }),
        "cancel_subagent" => Some(WorkerInvocation::Cancel { worker }),
        _ => None,
    };
    match invocation {
        Some(invocation) => SubagentToolCall::Valid(invocation),
        None => SubagentToolCall::InvalidParams("invalid subagent tool arguments".to_owned()),
    }
}
