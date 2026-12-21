use acpc_core::orchestration::{
    MCP_PROTOCOL_VERSIONS, SubagentToolCall, WorkerInvocation, await_handles, invoke_subagent_once,
    subagent_tool_call, subagent_tool_definitions,
};
use anyhow::{anyhow, bail};
use serde_json::{Value, json};

const MAX_MCP_REQUEST_BYTES: usize = 256 * 1024;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

fn initialize_diagnostics() {
    if let Ok(token) = std::env::var("ACPC_SUBAGENT_TOKEN") {
        acpc_core::diagnostics::register_secret(token);
    }
    if let Some(data_dir) = std::env::var("ACPC_DATA_DIR")
        .ok()
        .map(std::path::PathBuf::from)
    {
        acpc_core::diagnostics::initialize_from_environment(data_dir, None, false);
    }
}

pub async fn run_worker(action: &str, args: &[String]) -> anyhow::Result<()> {
    initialize_diagnostics();
    let usage = "usage: acpc-worker spawn [--label <slug>] [--stdin] [task] | await <handle>... [--timeout <seconds>] | resolve_review [--stdin] <ticket> [response-json] | cancel <handle>";
    if std::env::var("ACPC_SUBAGENT_TOKEN").is_err() {
        bail!("ACPC_SUBAGENT_TOKEN is not configured");
    }
    let endpoint = std::env::var("ACPC_SUBAGENT_SOCK")
        .map_err(|_| anyhow!("ACPC_SUBAGENT_SOCK is not configured"))?;

    let mut positional = Vec::new();
    let mut label = None;
    let mut use_stdin = false;
    let mut timeout_seconds = None;
    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
            "--label" => {
                let Some(value) = args.get(index + 1) else {
                    bail!(usage);
                };
                label = Some(value.clone());
                index += 2;
            }
            "--stdin" => {
                use_stdin = true;
                index += 1;
            }
            "--timeout" => {
                let Some(value) = args.get(index + 1) else {
                    bail!(usage);
                };
                timeout_seconds = Some(
                    value
                        .parse::<u64>()
                        .map_err(|_| anyhow!("timeout seconds must be an integer"))?,
                );
                index += 2;
            }
            _ => {
                positional.push(args[index].clone());
                index += 1;
            }
        }
    }

    let read_stdin = || -> anyhow::Result<String> {
        let mut buffer = String::new();
        std::io::Read::read_to_string(&mut std::io::stdin(), &mut buffer)?;
        Ok(buffer.trim_end().to_owned())
    };

    let invocation = match action {
        "spawn" => {
            if timeout_seconds.is_some() {
                bail!(usage);
            }
            if label
                .as_deref()
                .is_some_and(|value| value.trim().is_empty())
            {
                bail!(usage);
            }
            let task = if use_stdin {
                if !positional.is_empty() {
                    bail!(usage);
                }
                read_stdin()?
            } else {
                if positional.len() != 1 {
                    bail!(usage);
                }
                positional.remove(0)
            };
            if task.trim().is_empty() {
                bail!(usage);
            }
            WorkerInvocation::Spawn { label, task }
        }
        "await" => {
            if use_stdin || label.is_some() || positional.is_empty() {
                bail!(usage);
            }
            let handles = await_handles(None, Some(positional), timeout_seconds)
                .map_err(|error| anyhow!(error))?;
            WorkerInvocation::Await {
                handles,
                timeout_seconds,
            }
        }
        "cancel" => {
            if use_stdin || label.is_some() || timeout_seconds.is_some() || positional.len() != 1 {
                bail!(usage);
            }
            WorkerInvocation::Cancel {
                handle: positional.remove(0),
            }
        }
        "resolve_review" | "resolve" => {
            if label.is_some() || timeout_seconds.is_some() {
                bail!(usage);
            }
            let (ticket, raw) = if use_stdin {
                if positional.len() != 1 {
                    bail!(usage);
                }
                (positional.remove(0), read_stdin()?)
            } else {
                if positional.len() != 2 {
                    bail!(usage);
                }
                let ticket = positional.remove(0);
                let raw = positional.remove(0);
                (ticket, raw)
            };
            let response =
                serde_json::from_str::<acpc_protocol::orchestration::ReviewResponse>(&raw)
                    .map_err(|_| anyhow!("review response must be typed JSON"))?;
            WorkerInvocation::ResolveReview { ticket, response }
        }
        _ => bail!(usage),
    };
    match invoke_subagent_once(&endpoint, &invocation).await {
        Ok(result) => {
            println!("{result}");
            Ok(())
        }
        Err(error) => bail!(error.to_string()),
    }
}

pub async fn run_mcp() -> anyhow::Result<()> {
    initialize_diagnostics();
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
        let message = match serde_json::from_slice::<Value>(&line) {
            Ok(message) => message,
            Err(_) => {
                let mut stdout = stdout.lock().await;
                write_json(
                    &mut stdout,
                    json!({"jsonrpc":"2.0","id":Value::Null,"error":{"code":-32700,"message":"Parse error"}}),
                )
                .await?;
                continue;
            }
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
            Some(json!({
                "protocolVersion":version,
                "capabilities":{"tools":{"listChanged":false}},
                "serverInfo":{"name":"acpc-subagents","version":env!("CARGO_PKG_VERSION")},
                "instructions":acpc_core::orchestration::SUBAGENT_SERVER_INSTRUCTIONS
            }))
        }
        "ping" => Some(json!({})),
        "tools/list" => Some(json!({"tools":subagent_tool_definitions()})),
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
        acpc_core::diagnostics::log_error(
            "worker_mcp",
            "rpc_error_response",
            format!(
                "subagent MCP request rejected with {}: {}",
                error.get("code").and_then(Value::as_i64).unwrap_or(0),
                error.get("message").and_then(Value::as_str).unwrap_or("")
            ),
            acpc_core::diagnostics::LogFields::new()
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
