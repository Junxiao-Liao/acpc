use acpc_protocol::orchestration::ReviewResponse;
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
    let Some(arguments) = object.get("arguments").and_then(Value::as_object) else {
        return SubagentToolCall::InvalidParams("tool arguments must be an object".to_owned());
    };
    let string = |key: &str| {
        arguments
            .get(key)
            .and_then(Value::as_str)
            .map(str::to_owned)
    };
    let exact_keys = |keys: &[&str]| {
        arguments.len() == keys.len() && keys.iter().all(|key| arguments.contains_key(*key))
    };
    let invocation = match name {
        "spawn_subagent" if exact_keys(&["worker", "task"]) => {
            match (string("worker"), string("task")) {
                (Some(worker), Some(task)) => Some(WorkerInvocation::Spawn { worker, task }),
                _ => None,
            }
        }
        "send_subagent" if exact_keys(&["worker", "task"]) => {
            match (string("worker"), string("task")) {
                (Some(worker), Some(task)) => Some(WorkerInvocation::Send { worker, task }),
                _ => None,
            }
        }
        "list_subagents" if exact_keys(&[]) => Some(WorkerInvocation::List),
        "await_subagent" if exact_keys(&["handle"]) => {
            string("handle").map(|handle| WorkerInvocation::Await { handle })
        }
        "cancel_subagent" if exact_keys(&["handle"]) => {
            string("handle").map(|handle| WorkerInvocation::Cancel { handle })
        }
        "resolve_subagent_review" if exact_keys(&["ticket", "response"]) => {
            match (string("ticket"), arguments.get("response").cloned()) {
                (Some(ticket), Some(encoded)) => {
                    match serde_json::from_value::<ReviewResponse>(encoded) {
                        Ok(response) => Some(WorkerInvocation::ResolveReview { ticket, response }),
                        Err(_) => None,
                    }
                }
                _ => None,
            }
        }
        "spawn_subagent"
        | "send_subagent"
        | "list_subagents"
        | "await_subagent"
        | "cancel_subagent"
        | "resolve_subagent_review" => None,
        _ => {
            let name = name
                .chars()
                .filter(|character| !character.is_control())
                .take(80)
                .collect::<String>();
            return SubagentToolCall::InvalidParams(format!("Unknown tool: {name}"));
        }
    };
    match invocation {
        Some(invocation) => SubagentToolCall::Valid(invocation),
        None => SubagentToolCall::InvalidParams("invalid subagent tool arguments".to_owned()),
    }
}
