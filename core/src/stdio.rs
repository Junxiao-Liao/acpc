use std::collections::BTreeMap;
use std::future::Future;
use std::path::Path;
use std::process::Stdio;

use anyhow::Context;
use futures_util::{SinkExt, StreamExt};
use process_wrap::tokio::{ChildWrapper, CommandWrap, KillOnDrop};
use rust_i18n::t;
use serde_json::Value;
use tokio::io::AsyncReadExt;
use tokio::process::{ChildStderr, ChildStdin, ChildStdout, Command};
use tokio::sync::mpsc;
use tokio_util::codec::{FramedRead, FramedWrite, LinesCodec};

use crate::diagnostics::{LogFields, StderrCapture, log_error};
use crate::driver_error::DriverError;
use crate::transport::{CHANNEL_CAPACITY, MAX_FRAME_BYTES, WireTransport};
use crate::strings::stdio::{
    INVALID_OUTPUT_FRAME, MALFORMED_JSON, OUTGOING_FRAME_LIMIT, OUTPUT_FRAME_LIMIT, PROCESS_EXITED,
    PROCESS_OUTPUT_CLOSED, SERIALIZE_OUTGOING_FAILED, SPAWN_FAILED, STDERR_CAPTURE_TIMED_OUT,
    STDERR_UNAVAILABLE, STDIN_UNAVAILABLE, STDOUT_UNAVAILABLE, WRITE_INPUT_FAILED,
};


const SCRUBBED_ENVIRONMENT: &[&str] = &[
    "ACPC_BRIDGE_TOKEN",
    "ACPC_SUBAGENT_SOCK",
    "ACPC_SUBAGENT_TOKEN",
];

pub(crate) fn connect_stdio(
    command: &str,
    args: &[String],
    env: &BTreeMap<String, String>,
    cwd: &Path,
) -> anyhow::Result<WireTransport> {
    let mut process = Command::new(command);
    process.args(args).current_dir(cwd);
    for &name in SCRUBBED_ENVIRONMENT {
        process.env_remove(name);
    }
    for (name, value) in env {
        process.env(name, value);
    }

    connect_process(process, std::future::ready(()))
}

pub fn connect_process(
    mut process: Command,
    on_shutdown: impl Future<Output = ()> + Send + 'static,
) -> anyhow::Result<WireTransport> {
    process
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let command_label = format!("{program:?}", program = process.as_std().get_program());
    let mut wrapped = CommandWrap::from(process);
    wrapped.wrap(KillOnDrop);
    apply_process_tree_wrappers(&mut wrapped);
    let mut child = wrapped.spawn().context(t!(SPAWN_FAILED).to_string())?;
    let stdin = child
        .stdin()
        .take()
        .ok_or_else(|| DriverError::harness_disconnected(t!(STDIN_UNAVAILABLE).to_string()))?;
    let stdout = child
        .stdout()
        .take()
        .ok_or_else(|| DriverError::harness_disconnected(t!(STDOUT_UNAVAILABLE).to_string()))?;
    let stderr = child
        .stderr()
        .take()
        .ok_or_else(|| DriverError::harness_disconnected(t!(STDERR_UNAVAILABLE).to_string()))?;
    let stderr_capture = StderrCapture::new();
    let drain = tokio::spawn(drain_stderr(stderr, stderr_capture.clone()));
    let (outgoing_sender, outgoing_receiver) = mpsc::channel(CHANNEL_CAPACITY);
    let (incoming_sender, incoming_receiver) = mpsc::channel(CHANNEL_CAPACITY);
    let capture = stderr_capture.clone();
    let shutdown = tokio::spawn(async move {
        supervise_process(Supervision {
            child,
            stdin,
            stdout,
            outgoing: outgoing_receiver,
            incoming: incoming_sender,
            stderr_capture: capture,
            command_label,
            drain,
        })
        .await;
        on_shutdown.await;
    });
    Ok(WireTransport {
        outgoing: outgoing_sender,
        incoming: incoming_receiver,
        stderr: stderr_capture,
        shutdown,
    })
}

#[cfg(unix)]
fn apply_process_tree_wrappers(wrapped: &mut CommandWrap) {
    use process_wrap::tokio::ProcessGroup;

    wrapped.wrap(ProcessGroup::leader());
}

#[cfg(windows)]
fn apply_process_tree_wrappers(wrapped: &mut CommandWrap) {
    use process_wrap::tokio::{CreationFlags, JobObject};
    use windows::Win32::System::Threading::CREATE_NO_WINDOW;

    wrapped.wrap(CreationFlags(CREATE_NO_WINDOW));
    wrapped.wrap(JobObject);
}

#[cfg(not(any(unix, windows)))]
fn apply_process_tree_wrappers(_wrapped: &mut CommandWrap) {}

async fn drain_stderr(stderr: ChildStderr, capture: StderrCapture) {
    let mut reader = tokio::io::BufReader::new(stderr);
    let mut pending = String::new();
    let mut chunk = [0u8; 4096];
    loop {
        match reader.read(&mut chunk).await {
            Ok(0) | Err(_) => break,
            Ok(read) => {
                pending.push_str(&String::from_utf8_lossy(&chunk[..read]));
                while let Some(newline) = pending.find('\n') {
                    let line = pending[..newline].trim_end_matches('\r').to_owned();
                    capture.push_line(&line);
                    pending = pending[newline + 1..].to_owned();
                }
                if pending.len() > 2048 {
                    capture.push_line(&pending.clone());
                    pending.clear();
                }
            }
        }
    }
    if !pending.trim().is_empty() {
        capture.push_line(&pending);
    }
}

struct Supervision {
    child: Box<dyn ChildWrapper>,
    stdin: ChildStdin,
    stdout: ChildStdout,
    outgoing: mpsc::Receiver<Value>,
    incoming: mpsc::Sender<anyhow::Result<Value>>,
    stderr_capture: StderrCapture,
    command_label: String,
    drain: tokio::task::JoinHandle<()>,
}

enum SupervisionEnd {
    Reader(anyhow::Result<()>),
    Writer(anyhow::Result<()>),
    OwnerClosed,
}

impl SupervisionEnd {
    fn failed(&self) -> bool {
        match self {
            Self::Reader(result) | Self::Writer(result) => result.is_err(),
            Self::OwnerClosed => false,
        }
    }

    fn output_closed(&self) -> bool {
        matches!(self, Self::Reader(Ok(())))
    }

    fn into_error(self) -> Option<anyhow::Error> {
        match self {
            Self::Reader(Err(error)) | Self::Writer(Err(error)) => Some(error),
            _ => None,
        }
    }
}

async fn supervise_process(parts: Supervision) {
    let Supervision {
        mut child,
        stdin,
        stdout,
        outgoing,
        incoming,
        stderr_capture,
        command_label,
        drain,
    } = parts;
    let end = {
        let reader = read_frames(stdout, &incoming, &stderr_capture);
        let writer = write_frames(stdin, outgoing);
        tokio::pin!(reader, writer);
        tokio::select! {
            result = &mut reader => SupervisionEnd::Reader(result),
            result = &mut writer => SupervisionEnd::Writer(result),
            _ = incoming.closed() => SupervisionEnd::OwnerClosed,
        }
    };
    let failed = end.failed();
    let output_closed = end.output_closed();
    let end_error = end.into_error();
    let exited_before_kill = child.try_wait().ok().flatten();
    let process_exited_before_kill = exited_before_kill.is_some();
    let _ = child.start_kill();
    let status = child.wait().await.ok();
    let spontaneous_status = if output_closed || failed {
        exited_before_kill.or(status)
    } else {
        exited_before_kill
    };
    let exit_code = spontaneous_status.and_then(|status| status.code());
    let stderr_tail = if failed || spontaneous_status.is_some() {
        let tail = stderr_capture.tail(crate::diagnostics::REPORT_TAIL_LINES);
        stderr_capture.note_exit(exit_code);
        tail
    } else {
        String::new()
    };
    let process_lost = output_closed || process_exited_before_kill;
    let terminal = if process_lost {
        let message = exit_message(&command_label, exit_code);
        let error = if process_exited_before_kill {
            DriverError::harness_crashed(message)
        } else {
            DriverError::harness_disconnected(message)
        };
        if stderr_tail.trim().is_empty() {
            Some(error)
        } else {
            Some(error.context(stderr_tail))
        }
    } else {
        end_error
    };
    if let Some(error) = terminal {
        let _ = incoming.try_send(Err(error));
    }
    if tokio::time::timeout(std::time::Duration::from_secs(2), drain)
        .await
        .is_err()
    {
        stderr_capture.push_line(&t!(STDERR_CAPTURE_TIMED_OUT));
    }
    let exited_with_error = exit_code.is_some_and(|code| code != 0);
    let closed_output_without_clean_exit = output_closed && exit_code != Some(0);
    if exited_with_error || closed_output_without_clean_exit {
        let tail = stderr_capture.tail(crate::diagnostics::REPORT_TAIL_LINES);
        let message = exit_message(&command_label, exit_code);
        log_error(
            "harness",
            "unexpected_exit",
            message,
            LogFields::new().details(serde_json::json!({
                "command": command_label,
                "exit_code": exit_code,
                "output_closed": output_closed,
                "stderr_tail": tail,
            })),
        );
    }
}

fn exit_message(command_label: &str, exit_code: Option<i32>) -> String {
    exit_code.map_or_else(
        || t!(PROCESS_OUTPUT_CLOSED, command_label = command_label).to_string(),
        |code| t!(PROCESS_EXITED, command_label = command_label, code = code).to_string(),
    )
}

async fn write_frames(
    stdin: ChildStdin,
    mut outgoing: mpsc::Receiver<Value>,
) -> anyhow::Result<()> {
    let codec = LinesCodec::new_with_max_length(MAX_FRAME_BYTES);
    let mut frames = FramedWrite::new(stdin, codec);
    while let Some(value) = outgoing.recv().await {
        let line = serde_json::to_string(&value).map_err(|_| {
            DriverError::protocol_violation(t!(SERIALIZE_OUTGOING_FAILED).to_string())
        })?;
        if line.len() > MAX_FRAME_BYTES {
            return Err(DriverError::protocol_violation(
                t!(OUTGOING_FRAME_LIMIT).to_string(),
            ));
        }
        frames.send(line).await.map_err(|error| {
            DriverError::harness_disconnected(t!(WRITE_INPUT_FAILED, error = error).to_string())
        })?;
    }
    Ok(())
}

async fn read_frames(
    stdout: ChildStdout,
    incoming: &mpsc::Sender<anyhow::Result<Value>>,
    stderr_capture: &StderrCapture,
) -> anyhow::Result<()> {
    let codec = LinesCodec::new_with_max_length(MAX_FRAME_BYTES);
    let mut frames = FramedRead::new(stdout, codec);
    while let Some(frame) = frames.next().await {
        let line = frame
            .map_err(|_| DriverError::protocol_violation(t!(INVALID_OUTPUT_FRAME).to_string()))?;
        if line.len() > MAX_FRAME_BYTES {
            return Err(DriverError::protocol_violation(
                t!(OUTPUT_FRAME_LIMIT).to_string(),
            ));
        }
        let message = match serde_json::from_str::<Value>(&line) {
            Ok(message) => message,
            Err(_) => {
                let preview: String = line.chars().take(200).collect();
                let message = t!(MALFORMED_JSON).to_string();
                log_error(
                    "acp",
                    "malformed_frame",
                    message.clone(),
                    LogFields::new().details(serde_json::json!({
                        "preview": preview,
                        "stderr_tail": stderr_capture.tail(crate::diagnostics::REPORT_TAIL_LINES),
                    })),
                );
                return Err(DriverError::protocol_violation(message));
            }
        };
        if incoming.send(Ok(message)).await.is_err() {
            return Ok(());
        }
    }
    Ok(())
}
