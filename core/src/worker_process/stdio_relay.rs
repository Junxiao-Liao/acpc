use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

use crate::orchestration::{
    MCP_PROTOCOL_VERSIONS, SubagentToolCall, WorkerInvocation, invoke_subagent_once,
    subagent_tool_call, subagent_tool_definitions,
};

const MAX_MCP_REQUEST_BYTES: usize = 256 * 1024;

pub(super) async fn relay_stdio() -> anyhow::Result<()> {
    let stdin = tokio::io::stdin();
    let mut reader = BufReader::new(stdin);
    let stdout = std::sync::Arc::new(tokio::sync::Mutex::new(tokio::io::stdout()));
    loop {
        let mut line = Vec::new();
        let count = {
            let mut limited = (&mut reader).take((MAX_MCP_REQUEST_BYTES + 1) as u64);
            limited.read_until(b'\n', &mut line).await?
        };
        if count == 0 {
            break;
        }
        if line.len() > MAX_MCP_REQUEST_BYTES {
            while !line.ends_with(b"\n") {
                let mut discard = Vec::new();
                let mut limited = (&mut reader).take(8192);
                if limited.read_until(b'\n', &mut discard).await? == 0 {
                    break;
                }
                if discard.ends_with(b"\n") {
                    break;
                }
            }
            {
                let mut stdout = stdout.lock().await;
                write_json(
                    &mut stdout,
                    json!({"jsonrpc":"2.0","id":Value::Null,"error":{"code":-32600,"message":"Request too large"}}),
                )
                .await?;
            }
            continue;
        }
        if line.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        let Ok(message) = serde_json::from_slice::<Value>(&line) else {
            let mut stdout = stdout.lock().await;
            write_json(
                &mut stdout,
                json!({"jsonrpc":"2.0","id":Value::Null,"error":{"code":-32700,"message":"Parse error"}}),
            )
            .await?;
            continue;
        };
        if let Some((id, invocation)) = async_tool_invocation(&message) {
            let stdout = std::sync::Arc::clone(&stdout);
            tokio::spawn(async move {
                let result = tool_result(invoke_tool(invocation).await);
                let response = json!({"jsonrpc":"2.0","id":id,"result":result});
                let mut stdout = stdout.lock().await;
                let _ = write_json(&mut stdout, response).await;
            });
            continue;
        }
        if let Some(response) = handle_message(message).await {
            let mut stdout = stdout.lock().await;
            write_json(&mut stdout, response).await?;
        }
    }
    Ok(())
}

fn valid_request_id(id: &Value) -> bool {
    id.is_string() || id.as_i64().is_some() || id.as_u64().is_some()
}

fn async_tool_invocation(message: &Value) -> Option<(Value, WorkerInvocation)> {
    let id = message.get("id")?.clone();
    if !valid_request_id(&id)
        || message.get("jsonrpc").and_then(Value::as_str) != Some("2.0")
        || message.get("method").and_then(Value::as_str) != Some("tools/call")
    {
        return None;
    }
    let params = message.get("params")?;
    match subagent_tool_call(params) {
        SubagentToolCall::Valid(invocation) => Some((id, invocation)),
        SubagentToolCall::InvalidParams(_) => None,
    }
}

async fn handle_message(message: Value) -> Option<Value> {
    let id = message.get("id").cloned();
    let valid_id = id.as_ref().is_none_or(valid_request_id);
    let valid_envelope = message.is_object()
        && valid_id
        && message.get("jsonrpc").and_then(Value::as_str) == Some("2.0")
        && message.get("method").and_then(Value::as_str).is_some();
    if !valid_envelope {
        return Some(
            json!({"jsonrpc":"2.0","id":id.filter(valid_request_id).unwrap_or(Value::Null),"error":{"code":-32600,"message":"Invalid Request"}}),
        );
    }
    let method = message.get("method").and_then(Value::as_str).unwrap_or("");
    if id.is_none() && !method.starts_with("notifications/") {
        return Some(
            json!({"jsonrpc":"2.0","id":Value::Null,"error":{"code":-32600,"message":"Invalid Request"}}),
        );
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
            match crate::orchestration::subagent_server_instructions() {
                Ok(instructions) => Some(json!({
                    "protocolVersion":version,
                    "capabilities":{"tools":{"listChanged":false}},
                    "serverInfo":{"name":"acpc-subagents","version":env!("CARGO_PKG_VERSION")},
                    "instructions":instructions
                })),
                Err(error) => Some(json!({"error":{"code":-32603,"message":error.to_string()}})),
            }
        }
        "ping" => Some(json!({})),
        "tools/list" => match subagent_tool_definitions() {
            Ok(tools) => Some(json!({"tools":tools})),
            Err(error) => Some(json!({"error":{"code":-32603,"message":error.to_string()}})),
        },
        "tools/call" => {
            let params = message.get("params").cloned().unwrap_or_else(|| json!({}));
            match subagent_tool_call(&params) {
                SubagentToolCall::InvalidParams(message) => {
                    Some(json!({"error":{"code":-32602,"message":message}}))
                }
                SubagentToolCall::Valid(invocation) => {
                    Some(tool_result(invoke_tool(invocation).await))
                }
            }
        }
        "notifications/initialized" | "notifications/cancelled" => None,
        _ => Some(json!({"error":{"code":-32601,"message":"Method not supported"}})),
    }?;
    if let Some(error) = response.get("error").cloned() {
        crate::diagnostics::log_error(
            "worker_mcp",
            "rpc_error_response",
            format!(
                "subagent MCP request rejected with {}: {}",
                error.get("code").and_then(Value::as_i64).unwrap_or(0),
                error.get("message").and_then(Value::as_str).unwrap_or("")
            ),
            &crate::diagnostics::LogFields::new()
                .details(json!({"error": error, "method": method})),
        );
        return id.map(|id| json!({"jsonrpc":"2.0","id":id,"error":error}));
    }
    id.map(|id| json!({"jsonrpc":"2.0","id":id,"result":response}))
}

async fn invoke_tool(invocation: WorkerInvocation) -> Result<String, String> {
    let endpoint = std::env::var("ACPC_SUBAGENT_SOCK")
        .map_err(|_| "ACPC_SUBAGENT_SOCK is not configured".to_owned())?;
    invoke_subagent_once(&endpoint, &invocation)
        .await
        .map_err(|error| error.to_string())
}

fn tool_result(result: Result<String, String>) -> Value {
    match result {
        Ok(text) => json!({"content":[{"type":"text","text":text}],"isError":false}),
        Err(text) => json!({"content":[{"type":"text","text":text}],"isError":true}),
    }
}

async fn write_json(stdout: &mut tokio::io::Stdout, value: Value) -> anyhow::Result<()> {
    stdout
        .write_all(serde_json::to_string(&value)?.as_bytes())
        .await?;
    stdout.write_all(b"\n").await?;
    stdout.flush().await?;
    Ok(())
}
