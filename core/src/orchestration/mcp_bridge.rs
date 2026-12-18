use std::sync::Arc;

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use tokio::task::JoinHandle;

use crate::orchestration::control::ControlShared;
use crate::orchestration::mcp_http_policy::{accepts_streamable_response, allowed_local_origin};
use crate::orchestration::tool_call::{SubagentToolCall, subagent_tool_call};

const MAX_HEADER_BYTES: usize = 16 * 1024;
const MAX_BODY_BYTES: usize = 256 * 1024;
pub const MCP_PROTOCOL_VERSIONS: [&str; 4] =
    ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

pub(crate) struct McpEndpoint {
    pub url: String,
}

pub fn subagent_tool_definitions() -> Value {
    json!([
        {
            "name":"spawn_subagent",
            "description":"Spawn a one-shot downstream subagent for a bounded task and return its handle immediately.",
            "inputSchema":{
                "type":"object",
                "properties":{
                    "worker":{"type":"string","description":"Short display name; identity comes from the returned handle"},
                    "task":{"type":"string","description":"Bounded independently checkable task with explicit inputs and expected result"}
                },
                "required":["worker","task"],
                "additionalProperties":false
            }
        },
        {
            "name":"list_subagents",
            "description":"List this parent's live starting, running, reviewing or closing subagent assignments.",
            "inputSchema":{"type":"object","properties":{},"additionalProperties":false}
        },
        {
            "name":"await_subagent",
            "description":"Wait for one owned assignment handle and return either its terminal result or a review ticket.",
            "inputSchema":{
                "type":"object",
                "properties":{"handle":{"type":"string","description":"Opaque assignment handle returned by spawn"}},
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
                        "properties":{
                            "decision":{"type":"string","enum":["allow_once","deny","escalate","answer","cancel"]},
                            "content":{"type":"object"}
                        },
                        "required":["decision"],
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
    let task = tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let shared = Arc::clone(&shared);
            tokio::spawn(async move {
                let _ = handle_http(stream, shared).await;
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
            Some(json!({
                "protocolVersion":version,
                "capabilities":{"tools":{"listChanged":false}},
                "serverInfo":{"name":"acpc-subagents","version":env!("CARGO_PKG_VERSION")}
            }))
        }
        "ping" => Some(json!({})),
        "tools/list" => Some(json!({"tools":subagent_tool_definitions()})),
        "tools/call" => {
            let params = message.get("params").cloned().unwrap_or_else(|| json!({}));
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
        (Some(id), Some(result)) if result.get("error").is_some() => Some(json!({
            "jsonrpc":"2.0",
            "id":id,
            "error":result["error"].clone()
        })),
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

async fn handle_http(
    mut stream: tokio::net::TcpStream,
    shared: Arc<ControlShared>,
) -> anyhow::Result<()> {
    let (read, mut write) = stream.split();
    let mut reader = BufReader::new(read);
    let request_bytes = read_bounded_line(&mut reader).await?;
    if request_bytes.is_empty() {
        return Ok(());
    }
    if request_bytes.len() > MAX_HEADER_BYTES {
        write_http(&mut write, 413, "Payload Too Large", b"{}").await?;
        return Ok(());
    }
    let request_line = String::from_utf8_lossy(&request_bytes);
    let mut request_parts = request_line.split_whitespace();
    let method = request_parts
        .next()
        .unwrap_or_default()
        .to_ascii_uppercase();
    let path = request_parts.next().unwrap_or_default();
    let mut content_length = 0usize;
    let mut content_length_count = 0usize;
    let mut chunked_encoding = false;
    let mut content_type_count = 0usize;
    let mut authorization_count = 0usize;
    let mut origin_count = 0usize;
    let mut protocol_version_count = 0usize;
    let mut authorized = false;
    let mut json_content = false;
    let mut invalid_headers = false;
    let mut invalid_origin = false;
    let mut unsupported_protocol = false;
    let mut accept_seen = false;
    let mut accept_allowed = false;
    let mut header_bytes = request_line.len();
    loop {
        let bytes = read_bounded_line(&mut reader).await?;
        if bytes.is_empty() {
            return Ok(());
        }
        header_bytes += bytes.len();
        if header_bytes > MAX_HEADER_BYTES || bytes.len() > MAX_HEADER_BYTES {
            write_http(&mut write, 413, "Payload Too Large", b"{}").await?;
            return Ok(());
        }
        let line = String::from_utf8_lossy(&bytes);
        let trimmed = line.trim_end();
        if trimmed.is_empty() {
            break;
        }
        let lowercase = trimmed.to_ascii_lowercase();
        if let Some(value) = lowercase.strip_prefix("content-length:") {
            content_length_count += 1;
            match value.trim().parse() {
                Ok(length) => content_length = length,
                Err(_) => invalid_headers = true,
            }
        }
        if let Some(value) = lowercase.strip_prefix("transfer-encoding:").map(str::trim)
            && value.split(',').any(|token| token.trim() == "chunked")
        {
            chunked_encoding = true;
        }
        if let Some(value) = lowercase.strip_prefix("content-type:").map(str::trim) {
            content_type_count += 1;
            json_content = value
                .split(';')
                .next()
                .is_some_and(|media_type| media_type.trim() == "application/json");
        }
        if let Some(origin) = lowercase.strip_prefix("origin:").map(str::trim) {
            origin_count += 1;
            if !allowed_local_origin(origin) {
                invalid_origin = true;
            }
        }
        if let Some(version) = lowercase
            .strip_prefix("mcp-protocol-version:")
            .map(str::trim)
        {
            protocol_version_count += 1;
            if !MCP_PROTOCOL_VERSIONS.contains(&version) {
                unsupported_protocol = true;
            }
        }
        if let Some(accept) = lowercase.strip_prefix("accept:").map(str::trim) {
            accept_seen = true;
            accept_allowed |= accepts_streamable_response(accept);
        }
        let expected = format!("bearer {}", shared.token);
        if let Some(value) = lowercase.strip_prefix("authorization:").map(str::trim) {
            authorization_count += 1;
            if value == expected {
                authorized = true;
            }
        }
    }
    let bad_framing = if method == "POST" {
        if chunked_encoding {
            content_length_count > 0
        } else {
            content_length_count != 1
        }
    } else {
        content_length_count > 1
    };
    if bad_framing
        || content_type_count > 1
        || authorization_count > 1
        || origin_count > 1
        || protocol_version_count > 1
    {
        invalid_headers = true;
    }
    if content_length > MAX_BODY_BYTES {
        write_http(&mut write, 413, "Payload Too Large", b"{}").await?;
        return Ok(());
    }
    let body = if method == "POST" && chunked_encoding && !invalid_headers {
        match read_chunked_body(&mut reader).await {
            Ok(Some(bytes)) => bytes,
            Ok(None) => {
                write_http(&mut write, 413, "Payload Too Large", b"{}").await?;
                return Ok(());
            }
            Err(_) => {
                write_http(&mut write, 400, "Bad Request", b"{}").await?;
                return Ok(());
            }
        }
    } else if content_length > 0 {
        let mut body = vec![0; content_length];
        reader.read_exact(&mut body).await?;
        body
    } else {
        Vec::new()
    };
    if invalid_headers {
        write_http(&mut write, 400, "Bad Request", b"{}").await?;
        return Ok(());
    }
    if invalid_origin {
        write_http(&mut write, 403, "Forbidden", b"{}").await?;
        return Ok(());
    }
    if unsupported_protocol {
        write_http(&mut write, 400, "Bad Request", b"{}").await?;
        return Ok(());
    }
    if accept_seen && !accept_allowed {
        write_http(&mut write, 406, "Not Acceptable", b"{}").await?;
        return Ok(());
    }
    if path != "/mcp" {
        write_http(&mut write, 404, "Not Found", b"{}").await?;
        return Ok(());
    }
    if !authorized {
        write_http(&mut write, 401, "Unauthorized", b"{}").await?;
        return Ok(());
    }
    if method != "POST" {
        write_http(&mut write, 405, "Method Not Allowed", b"{}").await?;
        return Ok(());
    }
    if !json_content {
        write_http(&mut write, 415, "Unsupported Media Type", b"{}").await?;
        return Ok(());
    }
    let response = match serde_json::from_slice::<Value>(&body) {
        Ok(Value::Array(messages)) => {
            if messages.is_empty() {
                Some(json!({
                    "jsonrpc":"2.0",
                    "id":Value::Null,
                    "error":{"code":-32600,"message":"Invalid Request"}
                }))
            } else {
                let mut responses = Vec::new();
                for message in messages {
                    if let Some(response) = handle_mcp_message(Arc::clone(&shared), message).await {
                        responses.push(response);
                    }
                }
                (!responses.is_empty()).then_some(Value::Array(responses))
            }
        }
        Ok(message) => handle_mcp_message(shared, message).await,
        Err(_) => Some(json!({
            "jsonrpc":"2.0",
            "id":Value::Null,
            "error":{"code":-32700,"message":"Parse error"}
        })),
    };
    match response {
        Some(response) => {
            write_http(
                &mut write,
                200,
                "OK",
                serde_json::to_string(&response)?.as_bytes(),
            )
            .await?;
        }
        None => {
            write_http(&mut write, 202, "Accepted", b"").await?;
        }
    }
    Ok(())
}

async fn read_chunked_body<R: tokio::io::AsyncRead + Unpin>(
    reader: &mut BufReader<R>,
) -> anyhow::Result<Option<Vec<u8>>> {
    let mut out = Vec::new();
    loop {
        let line = read_bounded_line(reader).await?;
        if line.is_empty() {
            anyhow::bail!("unexpected eof in chunked body");
        }
        let header = String::from_utf8_lossy(&line);
        let size_hex = header.split(';').next().unwrap_or("").trim();
        let chunk_len = usize::from_str_radix(size_hex, 16)
            .map_err(|_| anyhow::anyhow!("invalid chunk size"))?;
        if chunk_len == 0 {
            let _ = read_bounded_line(reader).await?;
            return Ok(Some(out));
        }
        if out.len().saturating_add(chunk_len) > MAX_BODY_BYTES {
            return Ok(None);
        }
        let mut chunk = vec![0u8; chunk_len];
        reader.read_exact(&mut chunk).await?;
        out.extend_from_slice(&chunk);
        let crlf = read_bounded_line(reader).await?;
        if crlf != b"\r\n" && crlf != b"\n" {
            anyhow::bail!("invalid chunk terminator");
        }
    }
}

async fn read_bounded_line(reader: &mut (impl AsyncBufReadExt + Unpin)) -> anyhow::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    let mut limited = reader.take((MAX_HEADER_BYTES + 1) as u64);
    limited.read_until(b'\n', &mut bytes).await?;
    Ok(bytes)
}

async fn write_http(
    write: &mut tokio::net::tcp::WriteHalf<'_>,
    status: u16,
    reason: &str,
    body: &[u8],
) -> anyhow::Result<()> {
    let head = format!(
        "HTTP/1.1 {status} {reason}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
        body.len()
    );
    write.write_all(head.as_bytes()).await?;
    write.write_all(body).await?;
    write.flush().await?;
    Ok(())
}
