use std::sync::Arc;

use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio::task::JoinHandle;

use crate::orchestration::control::ControlShared;
use crate::orchestration::tool_call::{SubagentToolCall, subagent_tool_call};

pub(crate) const MAX_HEADER_BYTES: usize = 16 * 1024;
pub(crate) const MAX_BODY_BYTES: usize = 256 * 1024;
pub const MCP_PROTOCOL_VERSIONS: [&str; 4] =
    ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

pub(crate) struct McpEndpoint {
    pub url: String,
}

pub const SUBAGENT_SERVER_INSTRUCTIONS: &str =
    "Delegation tools for this session: spawn_subagent, await_subagent, resolve_subagent_review, cancel_subagent.";

pub fn subagent_tool_definitions() -> Value {
    json!([
        {
            "name":"spawn_subagent",
            "description":"Spawn a one-shot downstream worker for a bounded task and return its live handle once startup succeeds.",
            "inputSchema":{
                "type":"object",
                "properties":{
                    "label":{"type":"string","description":"Optional short display slug (a-z, 0-9, -, max 32 chars) shown in the UI."},
                    "task":{"type":"string","description":"Bounded independently checkable task with explicit inputs and expected result (max 16384 bytes)."}
                },
                "required":["task"],
                "additionalProperties":false
            }
        },
        {
            "name":"await_subagent",
            "description":"Wait for terminal results or review tickets for one or more owned handles, returning ready items first or pending handles after the timeout.",
            "inputSchema":{
                "type":"object",
                "properties":{
                    "handle":{"type":"string","minLength":1,"description":"Opaque assignment handle returned by spawn."},
                    "handles":{"type":"array","minItems":1,"items":{"type":"string","minLength":1},"description":"Multiple opaque assignment handles returned by spawn."},
                    "timeout_seconds":{"type":"integer","minimum":1,"maximum":300,"default":120,"description":"Maximum seconds to wait before returning pending handles."}
                },
                "anyOf":[{"required":["handle"]},{"required":["handles"]}],
                "additionalProperties":false
            }
        },
        {
            "name":"resolve_subagent_review",
            "description":"Resolve or escalate one owned review ticket exactly once. Check the ticket's allowed_decisions first: for decision='answer', pass content matching the ticket's answer_schema; omit content for allow_once/deny/escalate/cancel.",
            "inputSchema":{
                "type":"object",
                "properties":{
                    "ticket":{"type":"string","description":"Opaque review ticket returned by await."},
                    "response":{
                        "oneOf":[
                            {
                                "type":"object",
                                "properties":{
                                    "decision":{"const":"answer"},
                                    "content":{"type":"object"}
                                },
                                "required":["decision","content"],
                                "additionalProperties":false
                            },
                            {
                                "type":"object",
                                "properties":{
                                    "decision":{"type":"string","enum":["allow_once","deny","escalate","cancel"]}
                                },
                                "required":["decision"],
                                "additionalProperties":false
                            }
                        ]
                    }
                },
                "required":["ticket","response"],
                "additionalProperties":false
            }
        },
        {
            "name":"cancel_subagent",
            "description":"Cancel one owned assignment handle and wait for its cleanup.",
            "inputSchema":{
                "type":"object",
                "properties":{"handle":{"type":"string","description":"Opaque assignment handle returned by spawn."}},
                "required":["handle"],
                "additionalProperties":false
            }
        }
    ])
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
        crate::diagnostics::LogFields::new().details(json!({"port": port, "url": endpoint.url})),
    );
    let task = tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let shared = Arc::clone(&shared);
            tokio::spawn(async move {
                let _ = crate::orchestration::mcp_http_transport::handle_http(stream, shared).await;
            });
        }
    });
    Ok((endpoint, task))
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
    let response = match method {
        "initialize" => {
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
                crate::diagnostics::LogFields::new()
                    .details(json!({"requested": requested, "negotiated": version})),
            );
            Some(json!({
                "protocolVersion":version,
                "capabilities":{"tools":{"listChanged":false}},
                "serverInfo":{"name":"acpc-subagents","version":env!("CARGO_PKG_VERSION")},
                "instructions":SUBAGENT_SERVER_INSTRUCTIONS
            }))
        }
        "ping" => Some(json!({})),
        "tools/list" => Some(json!({"tools":subagent_tool_definitions()})),
        "tools/call" => {
            let params = message.get("params").cloned().unwrap_or_else(|| json!({}));
            crate::diagnostics::log(
                crate::diagnostics::LogLevel::Debug,
                "mcp_bridge",
                "tool_call",
                format!(
                    "MCP tool call {}",
                    params.get("name").and_then(Value::as_str).unwrap_or("")
                ),
                crate::diagnostics::LogFields::new().details(json!({
                    "tool": params.get("name").cloned().unwrap_or(Value::Null),
                    "arguments": params.get("arguments").cloned().unwrap_or(Value::Null),
                })),
            );
            match subagent_tool_call(&params) {
                SubagentToolCall::InvalidParams(message) => Some(json!({
                    "error":{"code":-32602,"message":message}
                })),
                SubagentToolCall::Valid(invocation) => {
                    Some(tool_result(shared.invoke(invocation).await))
                }
            }
        }
        "notifications/initialized" | "notifications/cancelled" => None,
        _ => Some(json!({
            "error":{"code":-32601,"message":"Method not supported"}
        })),
    };
    match (id, response) {
        (Some(id), Some(result)) if result.get("error").is_some() => {
            let error = result["error"].clone();
            crate::diagnostics::log_error(
                "mcp_bridge",
                "rpc_error_response",
                format!(
                    "MCP request rejected with {}: {}",
                    error.get("code").and_then(Value::as_i64).unwrap_or(0),
                    error.get("message").and_then(Value::as_str).unwrap_or("")
                ),
                crate::diagnostics::LogFields::new().details(json!({"error": error})),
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
