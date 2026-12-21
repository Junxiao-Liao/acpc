use std::path::PathBuf;
use std::sync::Arc;

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::task::JoinHandle;
use uuid::Uuid;

use crate::orchestration::control::{ControlShared, WorkerInvocation};
use crate::registry::Harness;

pub(crate) const SOCKET_ENV: &str = "ACPC_SUBAGENT_SOCK";
pub(crate) const TOKEN_ENV: &str = "ACPC_SUBAGENT_TOKEN";
const MAX_REQUEST_BYTES: usize = 64 * 1024;

#[derive(Clone)]
pub(crate) struct IpcEndpoint {
    pub location: String,
    cleanup_path: Option<PathBuf>,
    cleanup_directory: Option<PathBuf>,
}

impl IpcEndpoint {
    pub fn new() -> Self {
        endpoint()
    }

    pub fn cleanup(&self) {
        if let Some(path) = &self.cleanup_path {
            let _ = std::fs::remove_file(path);
        }
        if let Some(path) = &self.cleanup_directory {
            let _ = std::fs::remove_dir(path);
        }
    }
}

#[derive(Clone)]
pub(crate) struct PreparedShim {
    pub command: String,
    pub directory: PathBuf,
}

pub(crate) fn prepare_shim() -> anyhow::Result<Option<PreparedShim>> {
    let executable = std::env::current_exe()?;
    let directory = std::env::temp_dir().join(format!("acpc-worker-bin-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&directory)?;
    #[cfg(windows)]
    {
        let path = directory.join("acpc-worker.cmd");
        let script = format!("@echo off\r\n\"{}\" _worker %*\r\n", executable.display());
        std::fs::write(&path, script)?;
        Ok(Some(PreparedShim {
            command: "acpc-worker".to_owned(),
            directory,
        }))
    }
    #[cfg(not(windows))]
    {
        use std::os::unix::fs::PermissionsExt;

        let path = directory.join("acpc-worker");
        let script = format!(
            "#!/bin/sh\nexec {} _worker \"$@\"\n",
            shell_quote(&executable.to_string_lossy())
        );
        std::fs::write(&path, script)?;
        let mut permissions = std::fs::metadata(&path)?.permissions();
        permissions.set_mode(0o700);
        std::fs::set_permissions(&path, permissions)?;
        Ok(Some(PreparedShim {
            command: "acpc-worker".to_owned(),
            directory,
        }))
    }
}

pub(crate) fn fallback_command() -> String {
    let executable = std::env::current_exe()
        .map(|path| shell_quote(&path.to_string_lossy()))
        .unwrap_or_else(|_| "acpc".to_owned());
    format!("{executable} _worker")
}

pub(crate) fn inject_harness_env(
    harness: &Harness,
    endpoint: &IpcEndpoint,
    token: &str,
    shim: Option<&PreparedShim>,
) -> Harness {
    let mut harness = harness.clone();
    harness
        .env
        .insert(SOCKET_ENV.to_owned(), endpoint.location.clone());
    harness.env.insert(TOKEN_ENV.to_owned(), token.to_owned());
    if let Some(shim) = shim {
        let existing = harness
            .env
            .get("PATH")
            .map(std::ffi::OsString::from)
            .or_else(|| std::env::var_os("PATH"))
            .unwrap_or_default();
        let mut path = std::ffi::OsString::from(&shim.directory);
        if !existing.is_empty() {
            path.push(if cfg!(windows) { ";" } else { ":" });
            path.push(existing);
        }
        if let Some(path) = path.to_str() {
            harness.env.insert("PATH".to_owned(), path.to_owned());
        }
    }
    harness
}

pub(crate) async fn invoke_once(
    endpoint: &str,
    invocation: &WorkerInvocation,
) -> anyhow::Result<String> {
    invoke_once_impl(endpoint, invocation).await
}

pub(crate) fn invocation_request(invocation: &WorkerInvocation, token: &str) -> Value {
    let mut request = json!({"token":token});
    match invocation {
        WorkerInvocation::Spawn { label, task } => {
            request["action"] = json!("spawn");
            if let Some(label) = label {
                request["label"] = json!(label);
            }
            request["task"] = json!(task);
        }
        WorkerInvocation::Await {
            handles,
            timeout_seconds,
        } => {
            request["action"] = json!("await");
            request["handles"] = json!(handles);
            if let Some(timeout_seconds) = timeout_seconds {
                request["timeout_seconds"] = json!(timeout_seconds);
            }
        }
        WorkerInvocation::ResolveReview { ticket, response } => {
            request["action"] = json!("resolve_review");
            request["ticket"] = json!(ticket);
            request["response"] = serde_json::to_value(response).unwrap_or(Value::Null);
        }
        WorkerInvocation::Cancel { handle } => {
            request["action"] = json!("cancel");
            request["handle"] = json!(handle);
        }
    }
    request
}

async fn handle_connection(
    stream: impl tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
    shared: Arc<ControlShared>,
) -> anyhow::Result<()> {
    let (read, mut write) = tokio::io::split(stream);
    let mut reader = BufReader::new(read);
    loop {
        let mut line = Vec::new();
        let count = {
            let mut limited = (&mut reader).take((MAX_REQUEST_BYTES + 1) as u64);
            limited.read_until(b'\n', &mut line).await?
        };
        if count == 0 {
            return Ok(());
        }
        if line.len() > MAX_REQUEST_BYTES {
            crate::diagnostics::log_error(
                "ipc_bridge",
                "request_too_large",
                "subagent IPC request exceeded the size limit",
                crate::diagnostics::LogFields::new()
                    .details(json!({"max_bytes": MAX_REQUEST_BYTES})),
            );
            write_response(&mut write, Err("subagent request is too large".to_owned())).await?;
            return Ok(());
        }
        let line = String::from_utf8_lossy(&line);
        let response = match serde_json::from_str::<Value>(line.trim_end()) {
            Ok(request) => handle_request(&shared, request).await,
            Err(_) => {
                crate::diagnostics::log_error(
                    "ipc_bridge",
                    "malformed_request",
                    "subagent IPC request was not valid JSON",
                    crate::diagnostics::LogFields::new().details(json!({
                        "preview": line.chars().take(200).collect::<String>(),
                    })),
                );
                Err("invalid subagent JSON request".to_owned())
            }
        };
        write_response(&mut write, response).await?;
    }
}

async fn handle_request(shared: &Arc<ControlShared>, request: Value) -> Result<String, String> {
    if request.get("token").and_then(Value::as_str) != Some(shared.token.as_str()) {
        crate::diagnostics::log_error(
            "ipc_bridge",
            "invalid_token",
            "subagent IPC request presented an invalid token",
            crate::diagnostics::LogFields::new().details(json!({
                "action": request.get("action").cloned(),
            })),
        );
        return Err("invalid subagent token".to_owned());
    }
    let action = request
        .get("action")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let string = |key: &str| request.get(key).and_then(Value::as_str).map(str::to_owned);
    let invocation = match action {
        "spawn" => match string("task") {
            Some(task) => Ok(WorkerInvocation::Spawn {
                label: string("label").or_else(|| string("worker")),
                task,
            }),
            None => Err("spawn requires a task".to_owned()),
        },
        "await" => {
            let handles = match request.get("handles") {
                None | Some(Value::Null) => Ok(None),
                Some(Value::Array(items)) => items
                    .iter()
                    .map(|item| {
                        item.as_str()
                            .map(str::to_owned)
                            .ok_or_else(|| "handles must contain only strings".to_owned())
                    })
                    .collect::<Result<Vec<_>, _>>()
                    .map(Some),
                Some(_) => Err("handles must be an array".to_owned()),
            };
            let timeout_seconds = match request.get("timeout_seconds") {
                None | Some(Value::Null) => Ok(None),
                Some(value) => value
                    .as_u64()
                    .map(Some)
                    .ok_or_else(|| "timeout_seconds must be an integer".to_owned()),
            };
            match (handles, timeout_seconds) {
                (Ok(handles), Ok(timeout_seconds)) => crate::orchestration::control::await_handles(
                    string("handle"),
                    handles,
                    timeout_seconds,
                )
                .map(|handles| WorkerInvocation::Await {
                    handles,
                    timeout_seconds,
                }),
                (Err(error), _) | (_, Err(error)) => Err(error),
            }
        }
        "cancel" => match string("handle") {
            Some(handle) => Ok(WorkerInvocation::Cancel { handle }),
            None => Err("cancel requires a handle".to_owned()),
        },
        "resolve_review" => match (string("ticket"), request.get("response").cloned()) {
            (Some(ticket), Some(encoded)) => {
                match serde_json::from_value::<acpc_protocol::orchestration::ReviewResponse>(
                    encoded,
                ) {
                    Ok(response) => Ok(WorkerInvocation::ResolveReview { ticket, response }),
                    Err(_) => Err("resolve_review response must be typed JSON".to_owned()),
                }
            }
            _ => Err("resolve_review requires a ticket and response".to_owned()),
        },
        _ => Err("invalid subagent action; use spawn, await, resolve_review, or cancel".to_owned()),
    };
    let invocation = match invocation {
        Ok(invocation) => invocation,
        Err(error) => {
            crate::diagnostics::log_error(
                "ipc_bridge",
                "invalid_action",
                format!("subagent IPC action '{action}' was malformed or unsupported"),
                crate::diagnostics::LogFields::new().details(json!({
                    "action": action,
                    "error": error,
                })),
            );
            return Err(error);
        }
    };
    shared.invoke(invocation).await
}

async fn write_response(
    write: &mut (impl AsyncWriteExt + Unpin),
    response: Result<String, String>,
) -> anyhow::Result<()> {
    let payload = match response {
        Ok(result) => json!({"ok":true,"result":result}),
        Err(error) => json!({"ok":false,"error":error}),
    };
    write
        .write_all(serde_json::to_string(&payload)?.as_bytes())
        .await?;
    write.write_all(b"\n").await?;
    write.flush().await?;
    Ok(())
}

#[cfg(unix)]
fn endpoint() -> IpcEndpoint {
    let directory = std::env::temp_dir().join(format!("acpc-subagent-{}", Uuid::new_v4()));
    if std::fs::create_dir(&directory).is_ok() {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(metadata) = std::fs::metadata(&directory) {
            let mut permissions = metadata.permissions();
            permissions.set_mode(0o700);
            let _ = std::fs::set_permissions(&directory, permissions);
        }
    }
    let path = directory.join("control.sock");
    IpcEndpoint {
        location: path.to_string_lossy().into_owned(),
        cleanup_path: Some(path),
        cleanup_directory: Some(directory),
    }
}

#[cfg(not(unix))]
fn endpoint() -> IpcEndpoint {
    IpcEndpoint {
        location: "tcp://127.0.0.1:0".to_owned(),
        cleanup_path: None,
        cleanup_directory: None,
    }
}

#[cfg(unix)]
pub(crate) async fn start_listener(
    endpoint: &IpcEndpoint,
    shared: Arc<ControlShared>,
) -> anyhow::Result<(IpcEndpoint, JoinHandle<()>)> {
    let listener = tokio::net::UnixListener::bind(&endpoint.location)?;
    {
        use std::os::unix::fs::PermissionsExt;
        let mut permissions = std::fs::metadata(&endpoint.location)?.permissions();
        permissions.set_mode(0o600);
        std::fs::set_permissions(&endpoint.location, permissions)?;
    }
    let task = tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let shared = Arc::clone(&shared);
            tokio::spawn(async move {
                let _ = handle_connection(stream, shared).await;
            });
        }
    });
    Ok((endpoint.clone(), task))
}

#[cfg(not(unix))]
pub(crate) async fn start_listener(
    endpoint: &IpcEndpoint,
    shared: Arc<ControlShared>,
) -> anyhow::Result<(IpcEndpoint, JoinHandle<()>)> {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let port = listener.local_addr()?.port();
    let mut endpoint = endpoint.clone();
    endpoint.location = format!("tcp://127.0.0.1:{port}");
    let task = tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let shared = Arc::clone(&shared);
            tokio::spawn(async move {
                let _ = handle_connection(stream, shared).await;
            });
        }
    });
    Ok((endpoint, task))
}

#[cfg(unix)]
async fn invoke_once_impl(endpoint: &str, invocation: &WorkerInvocation) -> anyhow::Result<String> {
    use tokio::net::UnixStream;

    let stream = UnixStream::connect(endpoint).await?;
    invoke_stream(stream, invocation).await
}

#[cfg(not(unix))]
async fn invoke_once_impl(endpoint: &str, invocation: &WorkerInvocation) -> anyhow::Result<String> {
    let address = endpoint
        .strip_prefix("tcp://")
        .ok_or_else(|| anyhow::anyhow!("invalid subagent endpoint"))?;
    let stream = tokio::net::TcpStream::connect(address).await?;
    invoke_stream(stream, invocation).await
}

async fn invoke_stream(
    stream: impl tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
    invocation: &WorkerInvocation,
) -> anyhow::Result<String> {
    let token = std::env::var(TOKEN_ENV).unwrap_or_default();
    let (read, mut write) = tokio::io::split(stream);
    let request = invocation_request(invocation, &token);
    write
        .write_all(serde_json::to_string(&request)?.as_bytes())
        .await?;
    write.write_all(b"\n").await?;
    write.flush().await?;
    let mut reader = BufReader::new(read);
    let mut line = Vec::new();
    let count = {
        let mut limited = (&mut reader).take((MAX_REQUEST_BYTES + 1) as u64);
        limited.read_until(b'\n', &mut line).await?
    };
    if count == 0 {
        return Err(anyhow::anyhow!("subagent bridge closed without a response"));
    }
    if line.len() > MAX_REQUEST_BYTES {
        return Err(anyhow::anyhow!("subagent bridge response is too large"));
    }
    let response: Value = serde_json::from_slice(&line)?;
    if response.get("ok").and_then(Value::as_bool) == Some(true) {
        return Ok(response
            .get("result")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned());
    }
    let message = response
        .get("error")
        .and_then(Value::as_str)
        .unwrap_or("subagent operation failed")
        .to_owned();
    Err(anyhow::anyhow!(message))
}

fn shell_quote(text: &str) -> String {
    if cfg!(windows) {
        format!("\"{}\"", text.replace('"', "\\\""))
    } else {
        format!("'{}'", text.replace('\'', "'\"'\"'"))
    }
}
