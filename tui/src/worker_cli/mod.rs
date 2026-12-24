use acpc_core::orchestration::{
    MCP_PROTOCOL_VERSIONS, SubagentToolCall, WorkerInvocation, invoke_subagent_once,
    subagent_tool_call, subagent_tool_definitions,
};
use anyhow::{anyhow, bail};
use clap::{Args, Parser, Subcommand};
use rust_i18n::t;
use serde_json::{Value, json};

use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

use crate::cli::terminal_output::write_stdout_line;
use crate::strings::cli;

const MAX_MCP_REQUEST_BYTES: usize = 256 * 1024;

#[derive(Parser)]
#[command(name = "acpc-worker")]
struct WorkerCli {
    #[command(subcommand)]
    command: WorkerCommand,
}

#[derive(Subcommand)]
enum WorkerCommand {
    Delegate(DelegateArgs),
    Cancel(CancelArgs),
    #[command(name = "resolve-review", alias = "resolve_review")]
    ResolveReview(ResolveReviewArgs),
}

#[derive(Args)]
struct DelegateArgs {
    #[arg(long)]
    label: Option<String>,
    #[arg(long)]
    task: Option<String>,
    #[arg(long = "tasks-json")]
    tasks_json: Option<String>,
    #[arg(long = "resume-handle")]
    resume_handle: Option<String>,
    #[arg(long = "timeout-secs")]
    timeout_secs: Option<u64>,
    #[arg(long = "native-resume")]
    native_resume: bool,
    #[arg(long = "stdin")]
    use_stdin: bool,
    #[arg(num_args = 0..)]
    positional: Vec<String>,
}

#[derive(Args)]
struct CancelArgs {
    handle: String,
}

#[derive(Args)]
struct ResolveReviewArgs {
    #[arg(long = "stdin")]
    use_stdin: bool,
    ticket: String,
    response_json: Option<String>,
}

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

pub(crate) async fn run_worker(action: &str, args: &[String]) -> anyhow::Result<()> {
    initialize_diagnostics();
    if std::env::var("ACPC_SUBAGENT_TOKEN").is_err() {
        bail!(t!(cli::WORKER_TOKEN_NOT_CONFIGURED).to_string());
    }
    let endpoint = std::env::var("ACPC_SUBAGENT_SOCK")
        .map_err(|_| anyhow!(t!(cli::WORKER_SOCKET_NOT_CONFIGURED).to_string()))?;
    let argv = std::iter::once("acpc-worker")
        .chain(std::iter::once(action))
        .chain(args.iter().map(String::as_str));
    let parsed = WorkerCli::try_parse_from(argv).map_err(|error| anyhow!(error.to_string()))?;
    let invocation = match parsed.command {
        WorkerCommand::Delegate(arguments) => delegate_invocation(arguments)?,
        WorkerCommand::Cancel(arguments) => cancel_invocation(arguments)?,
        WorkerCommand::ResolveReview(arguments) => resolve_review_invocation(arguments)?,
    };
    match invoke_subagent_once(&endpoint, &invocation).await {
        Ok(result) => {
            write_stdout_line(result)?;
            Ok(())
        }
        Err(error) => bail!(error.to_string()),
    }
}

fn delegate_invocation(arguments: DelegateArgs) -> anyhow::Result<WorkerInvocation> {
    validate_delegate_arguments(&arguments)?;
    let arguments = delegate_json_value(arguments)?;
    parse_worker_operation("delegate", &arguments)
}

fn validate_delegate_arguments(arguments: &DelegateArgs) -> anyhow::Result<()> {
    let usage = || t!(cli::WORKER_USAGE).to_string();
    let json_input = arguments.tasks_json.is_some() || arguments.use_stdin;
    if arguments.use_stdin
        && (arguments.task.is_some()
            || arguments.tasks_json.is_some()
            || !arguments.positional.is_empty())
    {
        bail!(usage());
    }
    if json_input
        && (arguments.resume_handle.is_some()
            || arguments.timeout_secs.is_some()
            || arguments.native_resume)
    {
        bail!(t!(cli::WORKER_RESUME_FLAGS_REQUIRE_JSON).to_string());
    }
    if json_input {
        return Ok(());
    }
    match (
        arguments.task.as_ref(),
        arguments.positional.is_empty(),
        arguments.resume_handle.as_ref(),
    ) {
        (Some(_), true, _) | (None, false, _) | (None, true, Some(_)) => Ok(()),
        _ => bail!(usage()),
    }
}

fn delegate_json_value(arguments: DelegateArgs) -> anyhow::Result<Value> {
    if let Some(raw) = arguments.tasks_json {
        if arguments.label.is_some() {
            bail!(t!(cli::WORKER_LABEL_REQUIRES_TASK).to_string());
        }
        return delegate_json_arguments(&raw);
    }
    if arguments.use_stdin {
        let mut value = delegate_json_arguments(&read_stdin()?)?;
        if let (Some(label), Value::Object(object)) = (arguments.label.as_ref(), &mut value) {
            if object.contains_key("tasks") {
                bail!(t!(cli::WORKER_LABEL_REQUIRES_TASK).to_string());
            }
            object
                .entry("label".to_owned())
                .or_insert_with(|| Value::String(label.clone()));
        }
        return Ok(value);
    }
    let task = if let Some(task) = arguments.task {
        Some(task)
    } else if !arguments.positional.is_empty() {
        Some(arguments.positional.join(" "))
    } else {
        None
    };
    let mut object = serde_json::Map::new();
    if let Some(label) = arguments.label {
        object.insert("label".to_owned(), Value::String(label));
    }
    if let Some(task) = task {
        object.insert("task".to_owned(), Value::String(task));
    }
    if let Some(handle) = arguments.resume_handle {
        object.insert("resume_handle".to_owned(), Value::String(handle));
    }
    if let Some(timeout) = arguments.timeout_secs {
        object.insert("timeout_secs".to_owned(), json!(timeout));
    }
    if arguments.native_resume {
        object.insert("native_resume".to_owned(), Value::Bool(true));
    }
    Ok(Value::Object(object))
}

fn cancel_invocation(arguments: CancelArgs) -> anyhow::Result<WorkerInvocation> {
    parse_worker_operation("cancel", &json!({"handle": arguments.handle}))
}

fn resolve_review_invocation(arguments: ResolveReviewArgs) -> anyhow::Result<WorkerInvocation> {
    let usage = || t!(cli::WORKER_USAGE).to_string();
    let raw = if arguments.use_stdin {
        if arguments.response_json.is_some() {
            bail!(usage());
        }
        read_stdin()?
    } else {
        match arguments.response_json {
            Some(raw) => raw,
            None => bail!(usage()),
        }
    };
    let response = serde_json::from_str::<Value>(&raw)
        .map_err(|_| anyhow!(t!(cli::WORKER_MALFORMED_REVIEW_JSON).to_string()))?;
    parse_worker_operation(
        "resolve_review",
        &json!({"ticket": arguments.ticket, "response": response}),
    )
}

fn read_stdin() -> anyhow::Result<String> {
    let mut buffer = String::new();
    std::io::Read::read_to_string(&mut std::io::stdin(), &mut buffer)?;
    Ok(buffer.trim_end().to_owned())
}

fn parse_worker_operation(operation: &str, arguments: &Value) -> anyhow::Result<WorkerInvocation> {
    acpc_protocol::orchestration::parse_delegation_operation(operation, arguments)
        .map(WorkerInvocation::from)
        .map_err(|error| anyhow!(error))
}

fn delegate_json_arguments(raw: &str) -> anyhow::Result<Value> {
    let value = serde_json::from_str::<Value>(raw)
        .map_err(|_| anyhow!(t!(cli::WORKER_MALFORMED_DELEGATE_JSON).to_string()))?;
    match value {
        Value::Array(tasks) => Ok(json!({"tasks": tasks})),
        Value::Object(mut object) => {
            if let Some(action) = object.remove("action")
                && action.as_str() != Some("delegate")
            {
                bail!(t!(cli::WORKER_DELEGATE_ACTION_INVALID).to_string());
            }
            Ok(Value::Object(object))
        }
        _ => bail!(t!(cli::WORKER_DELEGATE_JSON_SHAPE).to_string()),
    }
}

pub(crate) async fn run_mcp() -> anyhow::Result<()> {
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
            match acpc_core::orchestration::subagent_server_instructions() {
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
        acpc_core::diagnostics::log_error(
            "worker_mcp",
            "rpc_error_response",
            format!(
                "subagent MCP request rejected with {}: {}",
                error.get("code").and_then(Value::as_i64).unwrap_or(0),
                error.get("message").and_then(Value::as_str).unwrap_or("")
            ),
            &acpc_core::diagnostics::LogFields::new()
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
