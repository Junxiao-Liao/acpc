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

pub const SUBAGENT_SERVER_INSTRUCTIONS: &str = "acpc subagent orchestration: prefer spawning parallel one-shot subagents for codebase exploration, multi-file reads or searches, independent research, and verification instead of filling your own context with raw search output; launch independent spawns before calling await_subagent. (1) spawn_subagent returns a live handle immediately after the downstream session started; 'worker' is only a short display slug (a-z, 0-9, -, max 32 chars) for UI tracking — do NOT pass harness or model names because the downstream harness and model are pre-configured by acpc per tier. (2) await_subagent waits up to timeout_seconds (default 90, clamped 1..=120) for a terminal result or a review ticket; a {\"type\":\"pending\"} result is normal — call await_subagent again with the same handle to keep waiting instead of polling list_subagents. (3) If await_subagent returns a review ticket, resolve it with resolve_subagent_review exactly once. (4) list_subagents shows live assignments plus unconsumed terminal outcomes. (5) cancel_subagent stops one handle. Finish your own answer only after every spawned handle is terminal, every review resolved or escalated, and every result incorporated; finished children cannot be reused — spawn a new bounded task instead.";

pub fn subagent_tool_definitions() -> Value {
    json!([
        {
            "name":"spawn_subagent",
            "description":"Spawn a one-shot downstream subagent for a bounded exploration, codebase research, multi-file search, verification, or implementation task and return its handle once the session started. Multiple independent read-only exploration subagents may run concurrently. Startup failures are returned immediately as errors.",
            "inputSchema":{
                "type":"object",
                "properties":{
                    "worker":{"type":"string","description":"Short display slug (a-z, 0-9, -, max 32 chars) for UI tracking; do NOT pass harness or model names — downstream harness/model are pre-configured by acpc."},
                    "task":{"type":"string","description":"Bounded independently checkable task with explicit inputs and expected result (max 16384 bytes)."}
                },
                "required":["worker","task"],
                "additionalProperties":false
            }
        },
        {
            "name":"list_subagents",
            "description":"List this parent's live starting, running, reviewing or closing subagent assignments, plus terminal outcomes not yet consumed by await_subagent.",
            "inputSchema":{"type":"object","properties":{},"additionalProperties":false}
        },
        {
            "name":"await_subagent",
            "description":"Wait up to timeout_seconds (default 90) for one owned assignment handle and return its terminal result or a review ticket. A pending result means the worker is still running — call await_subagent again with the same handle to keep waiting.",
            "inputSchema":{
                "type":"object",
                "properties":{
                    "handle":{"type":"string","description":"Opaque assignment handle returned by spawn"},
                    "timeout_seconds":{"type":"integer","minimum":1,"maximum":120,"description":"Maximum seconds to wait before returning a pending result (default 90, clamped to 1..=120)."}
                },
                "required":["handle"],
                "additionalProperties":false
            }
        },
        {
            "name":"resolve_subagent_review",
            "description":"Resolve or escalate one owned review ticket without starting a second assignment.",
            "inputSchema":{
                "type":"object",
                "properties":{
                    "ticket":{"type":"string","description":"Opaque review ticket returned by await"},
                    "response":{
                        "type":"object",
                        "oneOf":[
                            {
                                "properties":{
                                    "decision":{"type":"string","enum":["answer"]},
                                    "content":{"type":"object"}
                                },
                                "required":["decision","content"]
                            },
                            {
                                "properties":{
                                    "decision":{"type":"string","enum":["allow_once","deny","escalate","cancel"]}
                                },
                                "required":["decision"]
                            }
                        ],
                        "additionalProperties":false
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
                "properties":{"handle":{"type":"string","description":"Opaque assignment handle returned by spawn"}},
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
