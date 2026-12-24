use std::path::PathBuf;
use std::sync::Arc;

#[cfg(unix)]
use interprocess::local_socket::{GenericFilePath, ToFsName};
#[cfg(not(unix))]
use interprocess::local_socket::{GenericNamespaced, ToNsName};
use interprocess::local_socket::traits::tokio::Listener as _;
use interprocess::local_socket::{ConnectOptions, ListenerOptions, Name};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::task::JoinHandle;
use uuid::Uuid;

use crate::orchestration::control::{ControlShared, WorkerInvocation};
#[cfg(unix)]
use crate::orchestration::temp_artifacts::socket_artifact_directories;
use crate::orchestration::temp_artifacts::{SOCKET_DIRECTORY_PREFIX, write_pid_marker};

pub(crate) const SOCKET_ENV: &str = "ACPC_SUBAGENT_SOCK";
pub(crate) const TOKEN_ENV: &str = "ACPC_SUBAGENT_TOKEN";
const MAX_REQUEST_BYTES: usize = 256 * 1024;

#[derive(Clone)]
pub(crate) struct IpcEndpoint {
    pub location: String,
    cleanup_path: Option<PathBuf>,
    cleanup_directory: Option<PathBuf>,
    owner_directory: Option<PathBuf>,
}

impl IpcEndpoint {
    pub(crate) fn new() -> Self {
        endpoint()
    }

    pub(crate) fn cleanup(&self) {
        if let Some(path) = &self.cleanup_path {
            let _ = std::fs::remove_file(path);
        }
        if let Some(path) = &self.cleanup_directory {
            let _ = std::fs::remove_dir_all(path);
        }
        if let Some(path) = &self.owner_directory
            && Some(path) != self.cleanup_directory.as_ref()
        {
            let _ = std::fs::remove_dir_all(path);
        }
    }
}

pub(crate) async fn invoke_once(
    endpoint: &str,
    invocation: &WorkerInvocation,
) -> anyhow::Result<String> {
    invoke_once_impl(endpoint, invocation).await
}

pub(crate) fn invocation_request(invocation: &WorkerInvocation, token: &str) -> Value {
    let mut request = serde_json::Map::new();
    request.insert("token".to_owned(), json!(token));
    match invocation {
        WorkerInvocation::Delegate { tasks } => {
            request.insert("action".to_owned(), json!("delegate"));
            if tasks.len() == 1 {
                if let Some(task) = tasks.first() {
                    if let Some(label) = task.label.as_ref() {
                        request.insert("label".to_owned(), json!(label));
                    }
                    if let Some(text) = task.task.as_ref() {
                        request.insert("task".to_owned(), json!(text));
                    }
                    if let Some(handle) = task.resume_handle.as_ref() {
                        request.insert("resume_handle".to_owned(), json!(handle));
                    }
                    if let Some(timeout) = task.timeout_secs {
                        request.insert("timeout_secs".to_owned(), json!(timeout));
                    }
                    if task.native_resume {
                        request.insert("native_resume".to_owned(), json!(true));
                    }
                }
            } else {
                request.insert("tasks".to_owned(), json!(tasks));
            }
        }
        WorkerInvocation::ResolveReview { ticket, response } => {
            request.insert("action".to_owned(), json!("resolve_review"));
            request.insert("ticket".to_owned(), json!(ticket));
            request.insert(
                "response".to_owned(),
                serde_json::to_value(response).unwrap_or(Value::Null),
            );
        }
        WorkerInvocation::Cancel { handle } => {
            request.insert("action".to_owned(), json!("cancel"));
            request.insert("handle".to_owned(), json!(handle));
        }
    }
    Value::Object(request)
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
                &crate::diagnostics::LogFields::new()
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
                    &crate::diagnostics::LogFields::new().details(json!({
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
            &crate::diagnostics::LogFields::new().details(json!({
                "action": request.get("action").cloned(),
            })),
        );
        return Err("invalid subagent token".to_owned());
    }
    let action = request
        .get("action")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let mut arguments = request.as_object().cloned().unwrap_or_default();
    arguments.remove("token");
    arguments.remove("action");
    let invocation = acpc_protocol::orchestration::parse_delegation_operation(
        &action,
        &Value::Object(arguments),
    )
    .map(WorkerInvocation::from);
    let invocation = match invocation {
        Ok(invocation) => invocation,
        Err(error) => {
            crate::diagnostics::log_error(
                "ipc_bridge",
                "invalid_action",
                format!("subagent IPC action '{action}' was malformed or unsupported"),
                &crate::diagnostics::LogFields::new().details(json!({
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
    let name = format!("{SOCKET_DIRECTORY_PREFIX}{}", Uuid::new_v4());
    let (directory, owner_directory) = socket_artifact_directories(&name);
    let path = directory.join("control.sock");
    IpcEndpoint {
        location: path.to_string_lossy().into_owned(),
        cleanup_path: Some(path),
        cleanup_directory: Some(directory),
        owner_directory,
    }
}

#[cfg(not(unix))]
fn endpoint() -> IpcEndpoint {
    IpcEndpoint {
        location: format!("{SOCKET_DIRECTORY_PREFIX}{}", Uuid::new_v4()),
        cleanup_path: None,
        cleanup_directory: None,
        owner_directory: None,
    }
}

#[cfg(unix)]
fn endpoint_name(endpoint: &str) -> std::io::Result<Name<'_>> {
    endpoint.to_fs_name::<GenericFilePath>()
}

#[cfg(not(unix))]
fn endpoint_name(endpoint: &str) -> std::io::Result<Name<'_>> {
    endpoint.to_ns_name::<GenericNamespaced>()
}

fn prepare_endpoint_artifacts(endpoint: &IpcEndpoint) -> std::io::Result<()> {
    let mut artifact_directories = Vec::new();
    for directory in [&endpoint.cleanup_directory, &endpoint.owner_directory]
        .into_iter()
        .flatten()
    {
        if !artifact_directories.contains(directory) {
            artifact_directories.push(directory.clone());
        }
    }
    for directory in artifact_directories {
        crate::private_fs::create_private_dir_all(&directory)?;
        if let Err(error) = write_pid_marker(&directory) {
            let _ = std::fs::remove_dir_all(&directory);
            return Err(error);
        }
    }
    Ok(())
}

#[cfg(unix)]
fn restrict_endpoint_file(endpoint: &IpcEndpoint) -> std::io::Result<()> {
    crate::private_fs::set_private_file_mode(std::path::Path::new(&endpoint.location))
}

#[cfg(not(unix))]
fn restrict_endpoint_file(_: &IpcEndpoint) -> std::io::Result<()> {
    Ok(())
}

pub(crate) async fn start_listener(
    endpoint: &IpcEndpoint,
    shared: Arc<ControlShared>,
) -> anyhow::Result<(IpcEndpoint, JoinHandle<()>)> {
    prepare_endpoint_artifacts(endpoint)?;
    let name = endpoint_name(&endpoint.location)?;
    let listener = ListenerOptions::new().name(name).create_tokio()?;
    restrict_endpoint_file(endpoint)?;
    let task = tokio::spawn(async move {
        while let Ok(stream) = listener.accept().await {
            let shared = Arc::clone(&shared);
            tokio::spawn(async move {
                let _ = handle_connection(stream, shared).await;
            });
        }
    });
    Ok((endpoint.clone(), task))
}

async fn invoke_once_impl(endpoint: &str, invocation: &WorkerInvocation) -> anyhow::Result<String> {
    let name = endpoint_name(endpoint)?;
    let options = ConnectOptions::new().name(name);
    let stream = options
        .connect_tokio()
        .await
        .map_err(|error| anyhow::anyhow!("subagent control socket is unavailable: {error}"))?;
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
