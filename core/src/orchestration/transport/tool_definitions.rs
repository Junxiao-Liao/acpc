use serde_json::{Value, json};

use crate::orchestration::tool_copy::{ToolCopy, delegation_tool_copy};

pub(crate) fn delegation_server_instructions() -> anyhow::Result<String> {
    let copy = delegation_tool_copy()?;
    copy.delegate
        .server
        .map(|server| server.instructions)
        .ok_or_else(|| anyhow::anyhow!("delegate tool definition is missing server instructions"))
}

pub(crate) fn delegation_tool_definitions() -> anyhow::Result<Value> {
    let copy = delegation_tool_copy()?;
    Ok(json!([
        delegate_tool_definition(&copy.delegate),
        resolve_review_tool_definition(&copy.resolve_review),
        cancel_tool_definition(&copy.cancel),
    ]))
}

fn param_description<'a>(copy: &'a ToolCopy, name: &str) -> &'a str {
    copy.params
        .get(name)
        .map_or("", |param| param.description.as_str())
}

fn assignment_properties(delegate: &ToolCopy) -> Value {
    let label = param_description(delegate, "label");
    let task = param_description(delegate, "task");
    let resume_handle = param_description(delegate, "resume_handle");
    let timeout_secs = param_description(delegate, "timeout_secs");
    let native_resume = param_description(delegate, "native_resume");
    json!({
        "label":{"type":"string","minLength":1,"maxLength":32,"description":label},
        "task":{"type":"string","minLength":1,"maxLength":16384,"description":task},
        "resume_handle":{"type":"string","minLength":1,"maxLength":128,"description":resume_handle},
        "timeout_secs":{"type":"integer","minimum":1,"maximum":acpc_protocol::orchestration::DELEGATION_MAX_TIMEOUT_SECS,"description":timeout_secs},
        "native_resume":{"type":"boolean","description":native_resume}
    })
}

fn delegate_tool_definition(delegate: &ToolCopy) -> Value {
    let properties = assignment_properties(delegate);
    let tasks = param_description(delegate, "tasks");
    json!({
        "name":delegate.tool.name,
        "description":delegate.tool.description,
        "inputSchema":{
            "type":"object",
            "properties":{
                "label":properties.get("label").cloned().unwrap_or(Value::Null),
                "task":properties.get("task").cloned().unwrap_or(Value::Null),
                "resume_handle":properties.get("resume_handle").cloned().unwrap_or(Value::Null),
                "timeout_secs":properties.get("timeout_secs").cloned().unwrap_or(Value::Null),
                "native_resume":properties.get("native_resume").cloned().unwrap_or(Value::Null),
                "tasks":{
                    "type":"array",
                    "minItems":1,
                    "maxItems":8,
                    "items":{
                        "type":"object",
                        "properties":properties,
                        "anyOf":[{"required":["task"]},{"required":["resume_handle"]}],
                        "additionalProperties":false
                    },
                    "description":tasks
                }
            },
            "anyOf":[{"required":["task"]},{"required":["resume_handle"]},{"required":["tasks"]}],
            "not":{"anyOf":[
                {"required":["task","tasks"]},
                {"required":["label","tasks"]},
                {"required":["resume_handle","tasks"]},
                {"required":["timeout_secs","tasks"]},
                {"required":["native_resume","tasks"]}
            ]},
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
