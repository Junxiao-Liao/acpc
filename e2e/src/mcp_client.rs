use crate::failure_details::follow_async;
use serde_json::{Value, json};

pub struct McpToolOutcome {
    pub text: String,
    pub is_error: bool,
    pub rpc_error: Option<Value>,
}

pub fn is_stdio_config(config: &Value) -> bool {
    config.get("type").and_then(Value::as_str) == Some("stdio") || config.get("command").is_some()
}

fn tool_text(response: &Value) -> (String, bool, Option<Value>) {
    let result = response.get("result").cloned().unwrap_or_else(|| json!({}));
    let content = result.get("content").and_then(Value::as_array);
    let text = content.map_or_default(|parts| {
        parts
            .iter()
            .filter_map(|part| part.get("text").and_then(Value::as_str))
            .collect::<Vec<_>>()
            .join("")
    });
    let is_error = result.get("isError").and_then(Value::as_bool) == Some(true);
    let rpc_error = response.get("error").cloned();
    (text, is_error, rpc_error)
}

pub async fn call_tool(
    config: &Value,
    name: &str,
    arguments: Value,
) -> Result<McpToolOutcome, String> {
    let response = request(
        config,
        "tools/call",
        json!({"name": name, "arguments": arguments}),
    )
    .await?;
    let (text, is_error, rpc_error) = tool_text(&response);
    Ok(McpToolOutcome {
        text,
        is_error,
        rpc_error,
    })
}

pub async fn request(config: &Value, method: &str, params: Value) -> Result<Value, String> {
    if is_stdio_config(config) {
        stdio_request(config, method, params).await
    } else {
        http_request(config, method, params).await
    }
}

pub struct RawHttpOutcome {
    pub status: u16,
    pub body: String,
}

pub struct RawHttpFraming {
    pub use_config_auth: bool,
    pub content_type: bool,
    pub content_length: bool,
    pub chunked: bool,
}

pub async fn raw_http_request(
    config: &Value,
    method: &str,
    path: &str,
    headers: &[(String, String)],
    body: &str,
    framing: RawHttpFraming,
) -> Result<RawHttpOutcome, String> {
    let RawHttpFraming {
        use_config_auth,
        content_type,
        content_length,
        chunked,
    } = framing;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let url = config
        .get("url")
        .and_then(Value::as_str)
        .ok_or_else(|| "http MCP config missing url".to_owned())?;
    let parsed =
        reqwest::Url::parse(url).map_err(|error| format!("http MCP url invalid: {error}"))?;
    let host = parsed
        .host_str()
        .ok_or_else(|| "http MCP url missing host".to_owned())?
        .to_owned();
    let port = parsed
        .port_or_known_default()
        .ok_or_else(|| "http MCP url missing port".to_owned())?;
    let mut stream = tokio::time::timeout(
        std::time::Duration::from_secs(8),
        tokio::net::TcpStream::connect((host.as_str(), port)),
    )
    .await
    .map_err(|_| "http MCP raw connect timed out".to_owned())?
    .map_err(|error| format!("http MCP raw connect failed: {error}"))?;
    let mut request = format!(
        "{} {} HTTP/1.1\r\nhost: {}:{}\r\nconnection: close\r\n",
        method, path, host, port
    );
    if content_type {
        request.push_str("content-type: application/json\r\n");
    }
    if use_config_auth && let Some(items) = config.get("headers").and_then(Value::as_array) {
        for item in items {
            if let (Some(name), Some(value)) = (
                item.get("name").and_then(Value::as_str),
                item.get("value").and_then(Value::as_str),
            ) {
                request.push_str(&format!("{name}: {value}\r\n"));
            }
        }
    }
    for (name, value) in headers {
        request.push_str(&format!("{name}: {value}\r\n"));
    }
    if chunked {
        request.push_str("transfer-encoding: chunked\r\n");
    } else if content_length {
        request.push_str(&format!("content-length: {}\r\n", body.len()));
    }
    request.push_str("\r\n");
    if chunked {
        if !body.is_empty() {
            request.push_str(&format!("{:x}\r\n{body}\r\n", body.len()));
        }
        request.push_str("0\r\n\r\n");
    } else {
        request.push_str(body);
    }
    stream
        .write_all(request.as_bytes())
        .await
        .map_err(|error| format!("http MCP raw write failed: {error}"))?;
    let mut response = Vec::new();
    tokio::time::timeout(
        std::time::Duration::from_secs(8),
        stream.read_to_end(&mut response),
    )
    .await
    .map_err(|_| "http MCP raw response timed out".to_owned())?
    .map_err(|error| format!("http MCP raw read failed: {error}"))?;
    let text = String::from_utf8_lossy(&response).into_owned();
    let status = text
        .split_whitespace()
        .nth(1)
        .and_then(|value| value.parse::<u16>().ok())
        .ok_or_else(|| format!("http MCP raw response status missing: {text}"))?;
    let body = text
        .split_once("\r\n\r\n")
        .map_or_default(|(_, body)| body.to_owned());
    Ok(RawHttpOutcome { status, body })
}

fn initialize_payload(id: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "method": "initialize",
        "params": {
            "protocolVersion": "2025-06-18",
            "capabilities": {},
            "clientInfo": {"name": "fake-acp", "version": "0"},
        },
    })
}

async fn http_post(config: &Value, payload: &Value) -> Result<(u16, Option<Value>), String> {
    let url = config
        .get("url")
        .and_then(Value::as_str)
        .ok_or_else(|| "http MCP config missing url".to_owned())?;
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(12))
        .build()
        .map_err(|error| format!("http client build failed: {error}"))?;
    let mut request = client
        .post(url)
        .header("content-type", "application/json")
        .header("accept", "application/json, text/event-stream")
        .body(serde_json::to_string(payload).map_err(|error| error.to_string())?);
    if let Some(headers) = config.get("headers").and_then(Value::as_array) {
        for header in headers {
            let name = header.get("name").and_then(Value::as_str).unwrap_or("");
            let value = header.get("value").and_then(Value::as_str).unwrap_or("");
            if !name.is_empty() {
                request = request.header(name, value);
            }
        }
    }
    let response = request
        .send()
        .await
        .map_err(|error| format!("http MCP request failed: {error}"))?;
    let status = response.status().as_u16();
    let body = response
        .text()
        .await
        .map_err(|error| format!("http MCP body read failed: {error}"))?;
    if body.trim().is_empty() {
        return Ok((status, None));
    }
    let parsed = serde_json::from_str::<Value>(&body).ok();
    Ok((status, parsed))
}

async fn http_request(config: &Value, method: &str, params: Value) -> Result<Value, String> {
    let (status, initialized) = http_post(config, &initialize_payload("fake-init")).await?;
    if status != 200 || initialized.is_none() {
        return Err(format!("MCP initialize failed with HTTP {status}"));
    }
    let payload = json!({
        "jsonrpc": "2.0",
        "id": "fake-request",
        "method": method,
        "params": params,
    });
    let (status, response) = http_post(config, &payload).await?;
    let Some(response) = response else {
        return Err(format!(
            "MCP {method} returned HTTP {status} without a body"
        ));
    };
    Ok(response)
}

async fn stdio_request(config: &Value, method: &str, params: Value) -> Result<Value, String> {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    let command = config
        .get("command")
        .and_then(Value::as_str)
        .ok_or_else(|| "stdio MCP config missing command".to_owned())?;
    let args = config
        .get("args")
        .and_then(Value::as_array)
        .map_or_default(|items| {
            items
                .iter()
                .filter_map(|item| item.as_str().map(str::to_owned))
                .collect::<Vec<_>>()
        });
    let mut process = tokio::process::Command::new(command);
    process
        .args(&args)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true);
    if let Some(env) = config.get("env").and_then(Value::as_array) {
        for item in env {
            if let (Some(name), Some(value)) = (
                item.get("name").and_then(Value::as_str),
                item.get("value").and_then(Value::as_str),
            ) {
                process.env(name, value);
            }
        }
    }
    let mut child = process
        .spawn()
        .map_err(|error| format!("stdio MCP spawn failed: {error}"))?;
    let stderr = tokio::spawn(follow_async(
        "stdio MCP stderr".to_owned(),
        child.stderr.take(),
    ));
    let mut stdin = child
        .stdin
        .take()
        .ok_or_else(|| "stdio MCP stdin missing".to_owned())?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "stdio MCP stdout missing".to_owned())?;
    let mut reader = BufReader::new(stdout);
    let mut exchange = async |payload: Value| -> Result<Value, String> {
        let mut line = serde_json::to_string(&payload).map_err(|error| error.to_string())?;
        line.push('\n');
        stdin
            .write_all(line.as_bytes())
            .await
            .map_err(|error| format!("stdio MCP write failed: {error}"))?;
        stdin
            .flush()
            .await
            .map_err(|error| format!("stdio MCP flush failed: {error}"))?;
        let mut buffer = String::new();
        let read = tokio::time::timeout(
            std::time::Duration::from_secs(12),
            reader.read_line(&mut buffer),
        )
        .await
        .map_err(|_| "stdio MCP response timed out".to_owned())?
        .map_err(|error| format!("stdio MCP read failed: {error}"))?;
        if read == 0 {
            return Err("stdio MCP server closed".to_owned());
        }
        serde_json::from_str::<Value>(buffer.trim())
            .map_err(|error| format!("stdio MCP frame invalid: {error}"))
    };
    let initialized = exchange(initialize_payload("fake-init")).await;
    if let Err(error) = initialized {
        let _ = child.kill().await;
        let stderr = stderr.await.unwrap_or_default();
        return Err(format!(
            "stdio MCP initialize failed: {error}; stderr: {}",
            String::from_utf8_lossy(&stderr)
        ));
    }
    let payload = json!({
        "jsonrpc": "2.0",
        "id": "fake-request",
        "method": method,
        "params": params,
    });
    let response = exchange(payload).await;
    drop(stdin);
    let _ = child.kill().await;
    response
}
