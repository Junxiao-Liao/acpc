use std::path::Path;
use std::process::Stdio;

use anyhow::{Context, anyhow, ensure};
use futures_util::{SinkExt, StreamExt};
use serde_json::Value;
use tokio::process::{Child, ChildStdin, ChildStdout, Command};
use tokio::sync::mpsc;
use tokio_util::codec::{FramedRead, FramedWrite, LinesCodec};

use crate::registry::Harness;

const CHANNEL_CAPACITY: usize = 64;
const MAX_FRAME_BYTES: usize = 8 * 1024 * 1024;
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

pub struct WireTransport {
    pub outgoing: mpsc::Sender<Value>,
    pub incoming: mpsc::Receiver<anyhow::Result<Value>>,
    pub(crate) shutdown: tokio::task::JoinHandle<()>,
}

pub fn connect_stdio(harness: &Harness, cwd: &Path) -> anyhow::Result<WireTransport> {
    let Harness::Stdio { command, args, env } = harness;
    let mut process = Command::new(command);
    process
        .args(args)
        .current_dir(cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .env_clear();
    for &name in PASSED_ENVIRONMENT {
        if let Some(value) = std::env::var_os(name) {
            process.env(name, value);
        }
    }
    for (name, value) in env {
        process.env(name, value);
    }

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
    let shutdown = tokio::spawn(supervise_process(
        child,
        stdin,
        stdout,
        outgoing_receiver,
        incoming_sender,
    ));
    Ok(WireTransport {
        outgoing: outgoing_sender,
        incoming: incoming_receiver,
        shutdown,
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
