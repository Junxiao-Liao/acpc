use acpc_protocol::orchestration::ReviewResponse;
use serde_json::Value;

use crate::orchestration::control::WorkerInvocation;

pub enum SubagentToolCall {
    Valid(WorkerInvocation),
    InvalidParams(String),
}

struct Arguments<'a> {
    name: &'a str,
    values: &'a serde_json::Map<String, Value>,
}

impl Arguments<'_> {
    fn unexpected_keys(&self, allowed: &[&str]) -> Vec<String> {
        self.values
            .keys()
            .filter(|key| !allowed.contains(&key.as_str()))
            .cloned()
            .collect()
    }

    fn string(&self, key: &str) -> Result<Option<String>, String> {
        match self.values.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(value) => value
                .as_str()
                .map(|text| Some(text.to_owned()))
                .ok_or_else(|| format!("{} key '{}' must be a string", self.name, key)),
        }
    }

    fn required_string(&self, key: &str) -> Result<String, String> {
        match self.string(key)? {
            Some(value) if !value.is_empty() => Ok(value),
            _ => Err(format!("{} is missing required key '{}'", self.name, key)),
        }
    }

    fn validate_keys(&self, allowed: &[&str]) -> Result<(), String> {
        let unexpected = self.unexpected_keys(allowed);
        if unexpected.is_empty() {
            return Ok(());
        }
        Err(format!(
            "{} received unexpected key(s): {}; expected only {}",
            self.name,
            unexpected.join(", "),
            allowed
                .iter()
                .map(|key| format!("'{key}'"))
                .collect::<Vec<_>>()
                .join(" and ")
        ))
    }
}

fn timeout_seconds(arguments: &Arguments) -> Result<Option<u64>, String> {
    match arguments.values.get("timeout_seconds") {
        None | Some(Value::Null) => Ok(None),
        Some(value) => {
            let raw = value
                .as_u64()
                .or_else(|| value.as_f64().map(|float| float as u64))
                .ok_or_else(|| {
                    format!("{} key 'timeout_seconds' must be a number", arguments.name)
                })?;
            Ok(Some(raw.clamp(1, 120)))
        }
    }
}

pub fn subagent_tool_call(params: &Value) -> SubagentToolCall {
    let Some(object) = params.as_object() else {
        return SubagentToolCall::InvalidParams("tools/call params must be an object".to_owned());
    };
    let Some(name) = object.get("name").and_then(Value::as_str) else {
        return SubagentToolCall::InvalidParams("tools/call requires a tool name".to_owned());
    };
    let empty = serde_json::Map::new();
    let values = match object.get("arguments") {
        None | Some(Value::Null) => &empty,
        Some(Value::Object(map)) => map,
        Some(_) => {
            return SubagentToolCall::InvalidParams("tool arguments must be an object".to_owned());
        }
    };
    let arguments = Arguments { name, values };
    let known = matches!(
        name,
        "spawn_subagent"
            | "send_subagent"
            | "list_subagents"
            | "await_subagent"
            | "cancel_subagent"
            | "resolve_subagent_review"
    );
    if !known {
        let bounded = name
            .chars()
            .filter(|character| !character.is_control())
            .take(80)
            .collect::<String>();
        return SubagentToolCall::InvalidParams(format!("Unknown tool: {bounded}"));
    }
    match parse_invocation(&arguments) {
        Ok(invocation) => SubagentToolCall::Valid(invocation),
        Err(message) => SubagentToolCall::InvalidParams(message),
    }
}

fn parse_invocation(arguments: &Arguments) -> Result<WorkerInvocation, String> {
    match arguments.name {
        "spawn_subagent" | "send_subagent" => {
            arguments.validate_keys(&["worker", "task"])?;
            let worker = arguments.required_string("worker")?;
            let task = arguments.required_string("task")?;
            if arguments.name == "spawn_subagent" {
                Ok(WorkerInvocation::Spawn { worker, task })
            } else {
                Ok(WorkerInvocation::Send { worker, task })
            }
        }
        "list_subagents" => {
            arguments.validate_keys(&[])?;
            Ok(WorkerInvocation::List)
        }
        "await_subagent" => {
            arguments.validate_keys(&["handle", "timeout_seconds"])?;
            let handle = arguments.required_string("handle")?;
            let timeout_seconds = timeout_seconds(arguments)?;
            Ok(WorkerInvocation::Await {
                handle,
                timeout_seconds,
            })
        }
        "cancel_subagent" => {
            arguments.validate_keys(&["handle"])?;
            let handle = arguments.required_string("handle")?;
            Ok(WorkerInvocation::Cancel { handle })
        }
        "resolve_subagent_review" => {
            arguments.validate_keys(&["ticket", "response"])?;
            let ticket = arguments.required_string("ticket")?;
            let Some(encoded) = arguments.values.get("response").filter(|v| !v.is_null()) else {
                return Err("resolve_subagent_review is missing required key 'response'".to_owned());
            };
            if !encoded.is_object() {
                return Err("resolve_subagent_review key 'response' must be an object".to_owned());
            }
            let response = serde_json::from_value::<ReviewResponse>(encoded.clone()).map_err(
                |_| {
                    "resolve_subagent_review response must be an object with 'decision' one of allow_once, deny, escalate, answer, cancel; 'content' is only allowed for answer".to_owned()
                },
            )?;
            Ok(WorkerInvocation::ResolveReview { ticket, response })
        }
        other => Err(format!("Unknown tool: {other}")),
    }
}
