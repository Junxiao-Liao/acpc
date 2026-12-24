use std::sync::Arc;

use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio::task::JoinHandle;

use crate::orchestration::control::ControlShared;
use crate::orchestration::tool_call::{SubagentToolCall, subagent_tool_call};
use crate::orchestration::tool_copy::delegation_tool_copy;

pub(crate) const MAX_HEADER_BYTES: usize = 16 * 1024;
pub(crate) const MAX_BODY_BYTES: usize = 256 * 1024;
pub const MCP_PROTOCOL_VERSIONS: [&str; 4] =
    ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

pub(crate) struct McpEndpoint {
    pub url: String,
}

pub fn subagent_server_instructions() -> anyhow::Result<String> {
    let copy = delegation_tool_copy()?;
    copy.delegate
        .server
        .map(|server| server.instructions)
        .ok_or_else(|| anyhow::anyhow!("delegate tool definition is missing server instructions"))
}

pub fn subagent_tool_definitions() -> anyhow::Result<Value> {
    let copy = delegation_tool_copy()?;
    Ok(json!([
        delegate_tool_definition(&copy.delegate),
        resolve_review_tool_definition(&copy.resolve_review),
        cancel_tool_definition(&copy.cancel),
    ]))
}

fn param_description<'a>(copy: &'a crate::orchestration::tool_copy::ToolCopy, name: &str) -> &'a str {
    copy.params
        .get(name)
        .map_or("", |param| param.description.as_str())
}

fn assignment_properties(delegate: &crate::orchestration::tool_copy::ToolCopy) -> Value {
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

fn delegate_tool_definition(delegate: &crate::orchestration::tool_copy::ToolCopy) -> Value {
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

fn resolve_response_schema(resolve: &crate::orchestration::tool_copy::ToolCopy) -> Value {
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

fn resolve_review_tool_definition(resolve: &crate::orchestration::tool_copy::ToolCopy) -> Value {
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

fn cancel_tool_definition(cancel: &crate::orchestration::tool_copy::ToolCopy) -> Value {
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

pub(crate) async fn start_http(
    shared: Arc<ControlShared>,
) -> anyhow::Result<(McpEndpoint, JoinHandle<()>)> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let port = listener.local_addr()?.port();
    let endpoint = McpEndpoint {
        url: format!("http://127.0.0.1:{port}/mcp"),
    };
    crate::diagnostics::log(
        crate::diagnostics::LogLevel::Info,
        "mcp_bridge",
        "server_started",
        format!("MCP subagent bridge listening on port {port}"),
        &crate::diagnostics::LogFields::new().details(json!({"port": port, "url": endpoint.url})),
    );
    let task = tokio::spawn(async move {
        let _ = crate::orchestration::mcp_http_transport::serve(listener, shared).await;
    });
    Ok((endpoint, task))
}

fn initialize_result(message: &Value) -> Value {
    let requested = message
        .get("params")
        .and_then(|params| params.get("protocolVersion"))
        .and_then(Value::as_str);
    let version = requested
        .filter(|version| MCP_PROTOCOL_VERSIONS.contains(version))
        .unwrap_or(MCP_PROTOCOL_VERSIONS[0]);
    crate::diagnostics::log(
        crate::diagnostics::LogLevel::Info,
        "mcp_bridge",
        "initialize",
        format!("MCP initialize negotiated protocol {version}"),
        &crate::diagnostics::LogFields::new()
            .details(json!({"requested": requested, "negotiated": version})),
    );
    match subagent_server_instructions() {
        Ok(instructions) => json!({
            "protocolVersion":version,
            "capabilities":{"tools":{"listChanged":false}},
            "serverInfo":{"name":"acpc-subagents","version":env!("CARGO_PKG_VERSION")},
            "instructions":instructions
        }),
        Err(error) => json!({
            "error":{"code":-32603,"message":error.to_string()}
        }),
    }
}

async fn tool_call_result(shared: Arc<ControlShared>, message: &Value) -> Value {
    let params = message.get("params").cloned().unwrap_or_else(|| json!({}));
    crate::diagnostics::log(
        crate::diagnostics::LogLevel::Debug,
        "mcp_bridge",
        "tool_call",
        format!(
            "MCP tool call {}",
            params.get("name").and_then(Value::as_str).unwrap_or("")
        ),
        &crate::diagnostics::LogFields::new().details(json!({
            "tool": params.get("name").cloned().unwrap_or(Value::Null),
            "arguments": params.get("arguments").cloned().unwrap_or(Value::Null),
        })),
    );
    match subagent_tool_call(&params) {
        SubagentToolCall::InvalidParams(message) => json!({
            "error":{"code":-32602,"message":message}
        }),
        SubagentToolCall::Valid(invocation) => tool_result(shared.invoke(invocation).await),
    }
}

async fn method_result(
    shared: Arc<ControlShared>,
    method: &str,
    message: &Value,
) -> Option<Value> {
    match method {
        "initialize" => Some(initialize_result(message)),
        "ping" => Some(json!({})),
        "tools/list" => match subagent_tool_definitions() {
            Ok(tools) => Some(json!({"tools":tools})),
            Err(error) => Some(json!({
                "error":{"code":-32603,"message":error.to_string()}
            })),
        },
        "tools/call" => Some(tool_call_result(shared, message).await),
        "notifications/initialized" | "notifications/cancelled" => None,
        _ => Some(json!({
            "error":{"code":-32601,"message":"Method not supported"}
        })),
    }
}

fn rpc_response(id: Option<Value>, response: Option<Value>) -> Option<Value> {
    match (id, response) {
        (Some(id), Some(result)) if result.get("error").is_some() => {
            let error = result.get("error").cloned().unwrap_or(Value::Null);
            crate::diagnostics::log_error(
                "mcp_bridge",
                "rpc_error_response",
                format!(
                    "MCP request rejected with {}: {}",
                    error.get("code").and_then(Value::as_i64).unwrap_or(0),
                    error.get("message").and_then(Value::as_str).unwrap_or("")
                ),
                &crate::diagnostics::LogFields::new().details(json!({"error": error})),
            );
            Some(json!({
                "jsonrpc":"2.0",
                "id":id,
                "error":error
            }))
        }
        (Some(id), Some(result)) => Some(json!({
            "jsonrpc":"2.0",
            "id":id,
            "result":result
        })),
        _ => None,
    }
}

pub(crate) async fn handle_mcp_message(
    shared: Arc<ControlShared>,
    message: Value,
) -> Option<Value> {
    let id = message.get("id").cloned();
    let valid_id = id.as_ref().is_none_or(valid_request_id);
    let valid_envelope = message.is_object()
        && valid_id
        && message.get("jsonrpc").and_then(Value::as_str) == Some("2.0")
        && message.get("method").and_then(Value::as_str).is_some();
    if !valid_envelope {
        return Some(json!({
            "jsonrpc":"2.0",
            "id":id.filter(valid_request_id).unwrap_or(Value::Null),
            "error":{"code":-32600,"message":"Invalid Request"}
        }));
    }
    let method = message.get("method").and_then(Value::as_str).unwrap_or("");
    if id.is_none() && !method.starts_with("notifications/") {
        return Some(json!({
            "jsonrpc":"2.0",
            "id":Value::Null,
            "error":{"code":-32600,"message":"Invalid Request"}
        }));
    }
    let response = method_result(shared, method, &message).await;
    rpc_response(id, response)
}

fn valid_request_id(id: &Value) -> bool {
    id.is_string() || id.as_i64().is_some() || id.as_u64().is_some()
}

fn tool_result(result: Result<String, String>) -> Value {
    match result {
        Ok(text) => json!({
            "content":[{"type":"text","text":text}],
            "isError":false
        }),
        Err(text) => json!({
            "content":[{"type":"text","text":text}],
            "isError":true
        }),
    }
}
