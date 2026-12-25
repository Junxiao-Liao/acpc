use std::sync::Arc;

use serde_json::{Value, json};

use crate::orchestration::control::{ControlShared, WorkerInvocation};
use crate::orchestration::tool_call::{SubagentToolCall, subagent_tool_call};

pub(crate) const MCP_PROTOCOL_VERSIONS: [&str; 4] =
    ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

pub(crate) trait DelegationServer: Sync {
    fn describe_server(&self) -> impl Future<Output = anyhow::Result<String>> + Send;
    fn describe_tools(&self) -> impl Future<Output = anyhow::Result<Value>> + Send;
    fn invoke_tool(
        &self,
        invocation: WorkerInvocation,
    ) -> impl Future<Output = Result<String, String>> + Send;
}

impl DelegationServer for Arc<ControlShared> {
    async fn describe_server(&self) -> anyhow::Result<String> {
        self.server_instructions()
    }

    async fn describe_tools(&self) -> anyhow::Result<Value> {
        self.tool_definitions()
    }

    async fn invoke_tool(&self, invocation: WorkerInvocation) -> Result<String, String> {
        self.invoke(invocation).await
    }
}

async fn initialize_result(server: &impl DelegationServer, message: &Value) -> Value {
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
    match server.describe_server().await {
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

async fn tool_call_result(server: &impl DelegationServer, message: &Value) -> Value {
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
        SubagentToolCall::Valid(invocation) => tool_result(server.invoke_tool(invocation).await),
    }
}

async fn method_result(
    server: &impl DelegationServer,
    method: &str,
    message: &Value,
) -> Option<Value> {
    match method {
        "initialize" => Some(initialize_result(server, message).await),
        "ping" => Some(json!({})),
        "tools/list" => match server.describe_tools().await {
            Ok(tools) => Some(json!({"tools":tools})),
            Err(error) => Some(json!({
                "error":{"code":-32603,"message":error.to_string()}
            })),
        },
        "tools/call" => Some(tool_call_result(server, message).await),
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
    server: &impl DelegationServer,
    message: &Value,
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
    let response = method_result(server, method, message).await;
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
