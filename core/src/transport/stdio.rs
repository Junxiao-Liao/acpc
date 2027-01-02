use acpc_protocol::orchestration::FailureKind;
use std::future::Future;
use std::path::Path;
use std::pin::Pin;
use std::process::Stdio;
use std::time::Duration;

use anyhow::Context;
use process_wrap::tokio::{ChildWrapper, CommandWrap, KillOnDrop};
use rust_i18n::t;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::process::{ChildStderr, ChildStdin, ChildStdout, Command};
use tokio::sync::mpsc;
use tokio::time::timeout;

use super::incoming_lines::{IncomingLine, read_lines};
use super::installed_programs::program_to_start;
use super::process_tree::{own_process_tree, request_termination};
use super::{CHANNEL_CAPACITY, WireTransport};
use crate::diagnostics::{LogFields, StderrCapture, log_error};
use crate::failure::Failure;
use crate::native_delegation::{NativeDelegation, PreparedLaunch};
use crate::strings::stdio::{
    PROCESS_EXITED, PROCESS_LOST_BECAUSE, PROCESS_OUTPUT_CLOSED, SPAWN_FAILED,
    STDERR_CAPTURE_TIMED_OUT, STDERR_UNAVAILABLE, STDIN_UNAVAILABLE, STDOUT_UNAVAILABLE,
    WRITE_INPUT_FAILED,
};

const CLOSED_INPUT_GRACE: Duration = Duration::from_millis(500);
const UNREAD_OUTPUT_GRACE: Duration = Duration::from_secs(2);
const REMAINING_STDERR_GRACE: Duration = Duration::from_millis(500);
const TERMINATION_GRACE: Duration = Duration::from_millis(1500);

const REASON_WORDS: &[&str] = &["error", "exception", "fatal", "failed", "panic", "refused"];

const SCRUBBED_ENVIRONMENT: &[&str] = &[
    "ACPC_BRIDGE_TOKEN",
    "ACPC_REMOTE_CONTROL_TOKEN",
    "ACPC_SUBAGENT_SOCK",
    "ACPC_SUBAGENT_TOKEN",
];

pub(crate) fn connect_stdio(
    command: &str,
    launch: PreparedLaunch,
    cwd: &Path,
) -> anyhow::Result<WireTransport> {
    let configured_path = launch.env.get("PATH").map(String::as_str);
    let mut process = Command::new(program_to_start(command, configured_path, cwd));
    process.args(&launch.args).current_dir(cwd);
    for &name in SCRUBBED_ENVIRONMENT {
        process.env_remove(name);
    }
    for (name, value) in &launch.env {
        process.env(name, value);
    }
    let private_files = launch.private_files;
    let transport = connect_process(process, async { None }, async move { drop(private_files) })?;
    Ok(WireTransport {
        native_delegation: launch.native_delegation,
        ..transport
    })
}

pub fn connect_process(
    mut process: Command,
    cause_of_loss: impl Future<Output = Option<String>> + Send + 'static,
    on_shutdown: impl Future<Output = ()> + Send + 'static,
) -> anyhow::Result<WireTransport> {
    process
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let program = process.as_std().get_program();
    let command_label = format!("{program:?}");
    let not_started = t!(SPAWN_FAILED, program = program.to_string_lossy()).into_owned();
    let mut wrapped = CommandWrap::from(process);
    wrapped.wrap(KillOnDrop);
    own_process_tree(&mut wrapped);
    let mut child = wrapped.spawn().context(not_started)?;
    let stdin = child.stdin().take().ok_or_else(|| {
        Failure::error(FailureKind::HarnessLost, t!(STDIN_UNAVAILABLE).to_string())
    })?;
    let stdout = child.stdout().take().ok_or_else(|| {
        Failure::error(FailureKind::HarnessLost, t!(STDOUT_UNAVAILABLE).to_string())
    })?;
    let stderr = child.stderr().take().ok_or_else(|| {
        Failure::error(FailureKind::HarnessLost, t!(STDERR_UNAVAILABLE).to_string())
    })?;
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
            cause_of_loss: Box::pin(cause_of_loss),
        })
        .await;
        on_shutdown.await;
    });
    Ok(WireTransport {
        outgoing: outgoing_sender,
        incoming: incoming_receiver,
        stderr: stderr_capture,
        native_delegation: NativeDelegation::default(),
        shutdown,
    })
}

async fn drain_stderr(stderr: ChildStderr, capture: StderrCapture) {
    let mut reader = tokio::io::BufReader::new(stderr);
    let mut pending = String::new();
    let mut chunk = [0u8; 4096];
    loop {
        match reader.read(&mut chunk).await {
            Ok(0) | Err(_) => break,
            Ok(read) => {
                let slice = chunk.get(..read).unwrap_or(&chunk);
                pending.push_str(&String::from_utf8_lossy(slice));
                while let Some((line, rest)) = pending.split_once('\n') {
                    let trimmed = line.trim_end_matches('\r');
                    capture.push_line(trimmed);
                    pending = rest.to_owned();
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
    outgoing: mpsc::Receiver<String>,
    incoming: mpsc::Sender<anyhow::Result<IncomingLine>>,
    stderr_capture: StderrCapture,
    command_label: String,
    drain: tokio::task::JoinHandle<()>,
    cause_of_loss: Pin<Box<dyn Future<Output = Option<String>> + Send>>,
}

enum SupervisionEnd {
    Reader,
    Writer(anyhow::Result<()>),
    OwnerClosed,
}

impl SupervisionEnd {
    fn failed(&self) -> bool {
        matches!(self, Self::Writer(Err(_)))
    }

    fn output_closed(&self) -> bool {
        matches!(self, Self::Reader)
    }

    fn into_error(self) -> Option<anyhow::Error> {
        match self {
            Self::Writer(Err(error)) => Some(error),
            _ => None,
        }
    }
}

async fn supervise_process(parts: Supervision) {
    let Supervision {
        mut child,
        stdin,
        mut stdout,
        outgoing,
        incoming,
        stderr_capture,
        command_label,
        mut drain,
        cause_of_loss,
    } = parts;
    let end = {
        let reader = read_lines(&mut stdout, &incoming);
        let writer = write_lines(stdin, outgoing);
        tokio::pin!(reader, writer);
        tokio::select! {
            () = &mut reader => SupervisionEnd::Reader,
            result = &mut writer => match result {
                Ok(()) => SupervisionEnd::Writer(Ok(())),
                Err(error) => timeout(UNREAD_OUTPUT_GRACE, &mut reader)
                    .await
                    .map_or_else(
                        |_| SupervisionEnd::Writer(Err(error)),
                        |()| SupervisionEnd::Reader,
                    ),
            },
            _ = incoming.closed() => SupervisionEnd::OwnerClosed,
        }
    };
    let failed = end.failed();
    let output_closed = end.output_closed();
    let end_error = end.into_error();
    let exited_before_kill = child.try_wait().ok().flatten();
    let process_exited_before_kill = exited_before_kill.is_some();
    if !failed && !output_closed && !process_exited_before_kill {
        wait_for_voluntary_exit(child.as_mut(), &mut stdout).await;
    }
    let _ = child.start_kill();
    let status = child.wait().await.ok();
    let spontaneous_status = if output_closed || failed {
        exited_before_kill.or(status)
    } else {
        exited_before_kill
    };
    let exit_code = spontaneous_status.and_then(|status| status.code());
    let stderr_is_complete = timeout(REMAINING_STDERR_GRACE, &mut drain).await.is_ok();
    let stderr_tail = if failed || spontaneous_status.is_some() {
        let tail = stderr_capture.tail(crate::diagnostics::REPORT_TAIL_LINES);
        stderr_capture.note_exit(exit_code);
        tail
    } else {
        String::new()
    };
    let process_lost = output_closed || process_exited_before_kill;
    let terminal = if process_lost {
        let exit = exit_message(exit_code);
        let message = cause_of_loss.await.map_or_else(
            || lost_process_message(&exit, &stderr_tail),
            |reason| t!(PROCESS_LOST_BECAUSE, reason = reason, exit = exit).into_owned(),
        );
        Some(Failure::error(FailureKind::HarnessLost, message))
    } else {
        end_error
    };
    let reported = async move {
        if let Some(error) = terminal {
            let _ = incoming.send(Err(error)).await;
        }
    };
    let logged = async {
        if !stderr_is_complete && timeout(Duration::from_secs(2), drain).await.is_err() {
            stderr_capture.push_line(&t!(STDERR_CAPTURE_TIMED_OUT));
        }
        if exit_code.map_or(output_closed, |code| code != 0) {
            log_unexpected_exit(&command_label, exit_code, output_closed, &stderr_capture);
        }
    };
    tokio::join!(reported, logged);
}

fn log_unexpected_exit(
    command_label: &str,
    exit_code: Option<i32>,
    output_closed: bool,
    stderr_capture: &StderrCapture,
) {
    log_error(
        "harness",
        "unexpected_exit",
        exit_message(exit_code),
        &LogFields::new()
            .details(serde_json::json!({
                "command": command_label,
                "exit_code": exit_code,
                "output_closed": output_closed,
            }))
            .contents(serde_json::json!({
                "stderr_tail": stderr_capture.tail(crate::diagnostics::REPORT_TAIL_LINES),
            })),
    );
}

async fn wait_for_voluntary_exit(child: &mut dyn ChildWrapper, stdout: &mut ChildStdout) {
    let exit = async {
        if timeout(CLOSED_INPUT_GRACE, child.wait()).await.is_err() {
            request_termination(child);
            let _ = timeout(TERMINATION_GRACE, child.wait()).await;
        }
    };
    let discard_output = async {
        let _ = tokio::io::copy(stdout, &mut tokio::io::sink()).await;
        std::future::pending::<()>().await;
    };
    tokio::select! {
        () = exit => {}
        () = discard_output => {}
    }
}

fn exit_message(exit_code: Option<i32>) -> String {
    exit_code.map_or_else(
        || t!(PROCESS_OUTPUT_CLOSED).to_string(),
        |code| t!(PROCESS_EXITED, code = code).to_string(),
    )
}

fn lost_process_message(exit: &str, stderr_tail: &str) -> String {
    let lines: Vec<&str> = stderr_tail
        .lines()
        .filter(|line| !line.trim().is_empty())
        .collect();
    let names_an_error = |line: &&str| {
        let line = line.to_ascii_lowercase();
        REASON_WORDS.iter().any(|word| line.contains(word))
    };
    let Some(reason_index) = lines
        .iter()
        .rposition(names_an_error)
        .or_else(|| lines.len().checked_sub(1))
    else {
        return exit.to_owned();
    };
    let reason = lines.get(reason_index).copied().unwrap_or_default().trim();
    let first_line = t!(PROCESS_LOST_BECAUSE, reason = reason, exit = exit).to_string();
    let others = lines
        .iter()
        .enumerate()
        .filter(|(index, _)| *index != reason_index)
        .map(|(_, line)| (*line).to_owned());
    std::iter::once(first_line)
        .chain(others)
        .collect::<Vec<_>>()
        .join("\n")
}

async fn write_lines(
    mut stdin: ChildStdin,
    mut outgoing: mpsc::Receiver<String>,
) -> anyhow::Result<()> {
    while let Some(mut line) = outgoing.recv().await {
        line.push('\n');
        stdin.write_all(line.as_bytes()).await.map_err(|error| {
            Failure::error(
                FailureKind::HarnessLost,
                t!(WRITE_INPUT_FAILED, error = error).to_string(),
            )
        })?;
    }
    Ok(())
}
