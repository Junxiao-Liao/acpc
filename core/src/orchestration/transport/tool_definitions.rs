use serde_json::{Map, Value, json};

use crate::orchestration::control::ControlShared;
use crate::orchestration::policy::candidates::least_intelligent_first;
use crate::orchestration::tool_copy::{ToolCopy, delegation_tool_copy, server_instructions};
use crate::registry::TierCandidate;
use crate::research::{research_server_instructions, research_tool_definitions};

impl ControlShared {
    pub(crate) fn server_instructions(&self) -> anyhow::Result<String> {
        let delegation = || server_instructions(delegation_tool_copy()?.delegate);
        match self.research_seat() {
            None => delegation(),
            Some(seat) if !seat.may_delegate() => research_server_instructions(),
            Some(_) => Ok(format!(
                "{}\n{}",
                delegation()?,
                research_server_instructions()?
            )),
        }
    }

    pub(crate) fn tool_definitions(&self) -> anyhow::Result<Value> {
        let seat = self.research_seat();
        let mut tools = match seat {
            Some(seat) if !seat.may_delegate() => Vec::new(),
            _ => delegation_tool_definitions(&self.offered_candidates())?,
        };
        if let Some(seat) = seat {
            tools.extend(research_tool_definitions(seat)?);
        }
        Ok(Value::Array(tools))
    }
}

fn delegation_tool_definitions(candidates: &[TierCandidate]) -> anyhow::Result<Vec<Value>> {
    let copy = delegation_tool_copy()?;
    Ok(vec![
        delegate_tool_definition(&copy.delegate, candidates),
        message_tool_definition(&copy.message),
        resolve_review_tool_definition(&copy.resolve_review),
        cancel_tool_definition(&copy.cancel),
    ])
}

pub(crate) fn param_description<'a>(copy: &'a ToolCopy, name: &str) -> &'a str {
    copy.params
        .get(name)
        .map_or("", |param| param.description.as_str())
}

fn assignment_properties(delegate: &ToolCopy, candidates: &[TierCandidate]) -> Map<String, Value> {
    let label = param_description(delegate, "label");
    let task = param_description(delegate, "task");
    let candidate = param_description(delegate, "candidate");
    let resume_handle = param_description(delegate, "resume_handle");
    let timeout_secs = param_description(delegate, "timeout_secs");
    let native_resume = param_description(delegate, "native_resume");
    let tool_names = |name| json!({"type":"array","minItems":1,"items":{"type":"string","minLength":1},"description":param_description(delegate, name)});
    let names: Vec<String> =
        least_intelligent_first(candidates, |candidate| candidate.intelligence)
            .into_iter()
            .map(TierCandidate::name)
            .collect();
    [
        ("label", json!({"type":"string","minLength":1,"maxLength":32,"description":label})),
        ("task", json!({"type":"string","minLength":1,"maxLength":acpc_protocol::orchestration::DELEGATION_TASK_LIMIT_BYTES,"description":task})),
        ("candidate", json!({"type":"string","enum":names,"description":candidate})),
        ("resume_handle", json!({"type":"string","minLength":1,"maxLength":128,"description":resume_handle})),
        ("timeout_secs", json!({"type":"integer","minimum":0,"maximum":acpc_protocol::orchestration::DELEGATION_MAX_TIMEOUT_SECS,"description":timeout_secs})),
        ("native_resume", json!({"type":"boolean","description":native_resume})),
        ("allowed_tools", tool_names("allowed_tools")),
        ("denied_tools", tool_names("denied_tools")),
    ]
    .into_iter()
    .filter(|(name, _)| *name != "candidate" || !candidates.is_empty())
    .map(|(name, schema)| (name.to_owned(), schema))
    .collect()
}

fn delegate_tool_definition(delegate: &ToolCopy, candidates: &[TierCandidate]) -> Value {
    let assignment = assignment_properties(delegate, candidates);
    let new_assignment = if candidates.is_empty() {
        json!({"required":["task"]})
    } else {
        json!({"required":["task","candidate"]})
    };
    let resumed_assignment = json!({"required":["resume_handle"]});
    let not_in_a_batch: Vec<Value> = [
        "task",
        "label",
        "resume_handle",
        "timeout_secs",
        "native_resume",
        "allowed_tools",
        "denied_tools",
        "candidate",
    ]
    .into_iter()
    .filter(|name| assignment.contains_key(*name))
    .map(|name| json!({"required":[name,"tasks"]}))
    .collect();
    let mut properties = assignment.clone();
    properties.insert(
        "tasks".to_owned(),
        json!({
            "type":"array",
            "minItems":1,
            "maxItems":acpc_protocol::orchestration::DELEGATION_BATCH_LIMIT,
            "items":{
                "type":"object",
                "properties":assignment,
                "anyOf":[new_assignment,resumed_assignment],
                "additionalProperties":false
            },
            "description":param_description(delegate, "tasks")
        }),
    );
    json!({
        "name":delegate.tool.name,
        "description":delegate.tool.description,
        "inputSchema":{
            "type":"object",
            "properties":properties,
            "anyOf":[new_assignment,resumed_assignment,{"required":["tasks"]}],
            "not":{"anyOf":not_in_a_batch},
            "additionalProperties":false
        }
    })
}

fn resolve_response_schema(resolve: &ToolCopy) -> Value {
    let response = param_description(resolve, "response");
    let decision = param_description(resolve, "decision");
    let content = param_description(resolve, "content");
    json!({
        "type":"object",
        "description":response,
        "oneOf":[
            {
                "properties":{
                    "decision":{"const":"answer","description":decision},
                    "content":{"type":"object","description":content}
                },
                "required":["decision","content"],
                "additionalProperties":false
            },
            {
                "properties":{
                    "decision":{"type":"string","enum":["allow_once","deny","escalate","cancel"],"description":decision}
                },
                "required":["decision"],
                "additionalProperties":false
            }
        ]
    })
}

fn resolve_review_tool_definition(resolve: &ToolCopy) -> Value {
    let ticket = param_description(resolve, "ticket");
    json!({
        "name":resolve.tool.name,
        "description":resolve.tool.description,
        "inputSchema":{
            "type":"object",
            "properties":{
                "ticket":{"type":"string","minLength":1,"description":ticket},
                "response":resolve_response_schema(resolve)
            },
            "required":["ticket","response"],
            "additionalProperties":false
        }
    })
}

fn message_tool_definition(message: &ToolCopy) -> Value {
    let handle = param_description(message, "handle");
    let text = param_description(message, "message");
    json!({
        "name":message.tool.name,
        "description":message.tool.description,
        "inputSchema":{
            "type":"object",
            "properties":{
                "handle":{"type":"string","minLength":1,"maxLength":128,"description":handle},
                "message":{"type":"string","minLength":1,"maxLength":acpc_protocol::orchestration::DELEGATION_TASK_LIMIT_BYTES,"description":text}
            },
            "required":["handle","message"],
            "additionalProperties":false
        }
    })
}

fn cancel_tool_definition(cancel: &ToolCopy) -> Value {
    let handle = param_description(cancel, "handle");
    json!({
        "name":cancel.tool.name,
        "description":cancel.tool.description,
        "inputSchema":{
            "type":"object",
            "properties":{"handle":{"type":"string","minLength":1,"description":handle}},
            "required":["handle"],
            "additionalProperties":false
        }
    })
}
