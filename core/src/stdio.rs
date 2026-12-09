use std::collections::BTreeMap;
use std::future::Future;
use std::path::Path;
use std::process::Stdio;

use anyhow::{Context, anyhow, ensure};
use futures_util::{SinkExt, StreamExt};
use serde_json::Value;
use tokio::process::{Child, ChildStdin, ChildStdout, Command};
use tokio::sync::mpsc;
use tokio_util::codec::{FramedRead, FramedWrite, LinesCodec};

use crate::transport::{CHANNEL_CAPACITY, MAX_FRAME_BYTES, WireTransport};

const PASSED_ENVIRONMENT: &[&str] = &[
    "PATH",
    "HOME",
    "USERPROFILE",
    "SystemRoot",
    "TEMP",
    "TMP",
    "TMPDIR",
    "PATHEXT",
    "APPDATA",
    "LOCALAPPDATA",
];

pub(crate) fn connect_stdio(
    command: &str,
    args: &[String],
    env: &BTreeMap<String, String>,
    cwd: &Path,
) -> anyhow::Result<WireTransport> {
    let mut process = Command::new(command);
    process.args(args).current_dir(cwd).env_clear();
    for &name in PASSED_ENVIRONMENT {
        if let Some(value) = std::env::var_os(name) {
            process.env(name, value);
        }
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
        .stderr(Stdio::null())
        .kill_on_drop(true);
    let mut child = process.spawn().context("failed to spawn harness process")?;
    let stdin = child
        .stdin
        .take()
        .ok_or_else(|| anyhow!("harness stdin was unavailable"))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| anyhow!("harness stdout was unavailable"))?;
    let (outgoing_sender, outgoing_receiver) = mpsc::channel(CHANNEL_CAPACITY);
    let (incoming_sender, incoming_receiver) = mpsc::channel(CHANNEL_CAPACITY);
    let shutdown = tokio::spawn(async move {
        supervise_process(child, stdin, stdout, outgoing_receiver, incoming_sender).await;
        on_shutdown.await;
    });
    Ok(WireTransport {
        outgoing: outgoing_sender,
        incoming: incoming_receiver,
        shutdown,
        remote: None,
    })
}

async fn supervise_process(
    mut child: Child,
    stdin: ChildStdin,
    stdout: ChildStdout,
    outgoing: mpsc::Receiver<Value>,
    incoming: mpsc::Sender<anyhow::Result<Value>>,
) {
    let result = {
        let reader = read_frames(stdout, &incoming);
        let writer = write_frames(stdin, outgoing);
        tokio::pin!(reader, writer);
        tokio::select! {
            result = &mut reader => result,
            result = &mut writer => result,
            _ = incoming.closed() => Ok(()),
        }
    };
    if let Err(error) = result {
        let _ = incoming.send(Err(error)).await;
    }
    let _ = child.start_kill();
    let _ = child.wait().await;
}

async fn write_frames(
    stdin: ChildStdin,
    mut outgoing: mpsc::Receiver<Value>,
) -> anyhow::Result<()> {
    let codec = LinesCodec::new_with_max_length(MAX_FRAME_BYTES);
    let mut frames = FramedWrite::new(stdin, codec);
    while let Some(value) = outgoing.recv().await {
        let line = serde_json::to_string(&value)
            .map_err(|_| anyhow!("failed to serialize outgoing message"))?;
        if line.len() > MAX_FRAME_BYTES {
            anyhow::bail!("outgoing message exceeds the frame limit");
        }
        frames
            .send(line)
            .await
            .map_err(|error| anyhow!("failed to write harness input: {error}"))?;
    }
    Ok(())
}

async fn read_frames(
    stdout: ChildStdout,
    incoming: &mpsc::Sender<anyhow::Result<Value>>,
) -> anyhow::Result<()> {
    let codec = LinesCodec::new_with_max_length(MAX_FRAME_BYTES);
    let mut frames = FramedRead::new(stdout, codec);
    while let Some(frame) = frames.next().await {
        let line = frame.map_err(|_| anyhow!("invalid harness output frame"))?;
        ensure!(
            line.len() <= MAX_FRAME_BYTES,
            "harness output exceeded the frame limit"
        );
        let message = serde_json::from_str::<Value>(&line)
            .map_err(|_| anyhow!("harness emitted malformed JSON"))?;
        if incoming.send(Ok(message)).await.is_err() {
            return Ok(());
        }
    }
    Ok(())
}
