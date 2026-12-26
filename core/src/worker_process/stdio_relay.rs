use std::sync::Arc;

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader, Stdin, Stdout};
use tokio::sync::Mutex;

use super::shell_command::control_socket;
use crate::orchestration::mcp_messages::{DelegationServer, handle_mcp_message};
use crate::orchestration::{
    WorkerInvocation, describe_subagent_server, describe_subagent_tools, invoke_subagent_once,
};

const MAX_MCP_REQUEST_BYTES: usize = 32 * 1024 * 1024;

struct ParentSession;

impl DelegationServer for ParentSession {
    async fn describe_server(&self) -> anyhow::Result<String> {
        describe_subagent_server(&control_socket()?).await
    }

    async fn describe_tools(&self) -> anyhow::Result<Value> {
        describe_subagent_tools(&control_socket()?).await
    }

    async fn invoke_tool(&self, invocation: WorkerInvocation) -> Result<String, String> {
        let endpoint = control_socket().map_err(|error| error.to_string())?;
        invoke_subagent_once(&endpoint, &invocation)
            .await
            .map_err(|error| error.to_string())
    }
}

pub(super) async fn relay_stdio() -> anyhow::Result<()> {
    let mut reader = BufReader::new(tokio::io::stdin());
    let stdout = Arc::new(Mutex::new(tokio::io::stdout()));
    while let Some(request) = next_request(&mut reader).await? {
        match request {
            Ok(message) if is_tool_call(&message) => {
                let stdout = Arc::clone(&stdout);
                tokio::spawn(async move { answer(&message, &stdout).await });
            }
            Ok(message) => answer(&message, &stdout).await?,
            Err(problem) => write_json(&stdout, problem).await?,
        }
    }
    Ok(())
}

async fn next_request(
    reader: &mut BufReader<Stdin>,
) -> anyhow::Result<Option<Result<Value, Value>>> {
    loop {
        let mut line = Vec::new();
        let count = {
            let mut limited = (&mut *reader).take((MAX_MCP_REQUEST_BYTES + 1) as u64);
            limited.read_until(b'\n', &mut line).await?
        };
        if count == 0 {
            return Ok(None);
        }
        if line.len() > MAX_MCP_REQUEST_BYTES {
            skip_rest_of_line(reader, &line).await?;
            return Ok(Some(Err(rpc_problem(-32600, "Request too large"))));
        }
        if line.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        let message = serde_json::from_slice(&line).map_err(|_| rpc_problem(-32700, "Parse error"));
        return Ok(Some(message));
    }
}

async fn skip_rest_of_line(reader: &mut BufReader<Stdin>, start: &[u8]) -> anyhow::Result<()> {
    let mut ended = start.ends_with(b"\n");
    while !ended {
        let mut skipped = Vec::new();
        let mut limited = (&mut *reader).take(8192);
        let count = limited.read_until(b'\n', &mut skipped).await?;
        ended = count == 0 || skipped.ends_with(b"\n");
    }
    Ok(())
}

fn rpc_problem(code: i64, message: &str) -> Value {
    json!({"jsonrpc":"2.0","id":Value::Null,"error":{"code":code,"message":message}})
}

fn is_tool_call(message: &Value) -> bool {
    message.get("method").and_then(Value::as_str) == Some("tools/call")
}

async fn answer(message: &Value, stdout: &Mutex<Stdout>) -> anyhow::Result<()> {
    match handle_mcp_message(&ParentSession, message).await {
        Some(response) => write_json(stdout, response).await,
        None => Ok(()),
    }
}

async fn write_json(stdout: &Mutex<Stdout>, value: Value) -> anyhow::Result<()> {
    let mut line = serde_json::to_vec(&value)?;
    line.push(b'\n');
    let mut stdout = stdout.lock().await;
    stdout.write_all(&line).await?;
    stdout.flush().await?;
    Ok(())
}
