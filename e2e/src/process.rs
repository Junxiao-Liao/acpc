use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::Notify;

use crate::failure_details::{ShownAsyncCommand, show};

pub struct ChildGuard {
    child: Box<dyn process_wrap::tokio::ChildWrapper>,
}

impl ChildGuard {
    pub fn spawn(command: tokio::process::Command) -> anyhow::Result<(Self, u32)> {
        show("start", &format!("{:?}", command.as_std()));
        let mut wrapped = crate::process_control::wrapped_command(command);
        let child = wrapped.spawn()?;
        let pid = child.id().unwrap_or(0);
        Ok((Self { child }, pid))
    }

    pub fn pid(&self) -> u32 {
        self.child.id().unwrap_or(0)
    }

    pub fn signal(&self, signal: ProcessSignal) {
        #[cfg(unix)]
        {
            let _ = self.child.signal(signal.native() as i32);
        }
        #[cfg(not(unix))]
        {
            let _ = signal;
        }
    }

    pub async fn terminate(&mut self) {
        self.signal(ProcessSignal::Terminate);
        let deadline = Instant::now() + Duration::from_millis(800);
        loop {
            if self.child.try_wait().ok().flatten().is_some() {
                return;
            }
            if Instant::now() >= deadline {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        let _ = self.child.start_kill();
        let _ = self.child.wait().await;
    }
}

impl Drop for ChildGuard {
    fn drop(&mut self) {
        let _ = self.child.start_kill();
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProcessSignal {
    Interrupt,
    Terminate,
}

impl ProcessSignal {
    #[cfg(unix)]
    fn native(self) -> nix::sys::signal::Signal {
        match self {
            Self::Interrupt => nix::sys::signal::Signal::SIGINT,
            Self::Terminate => nix::sys::signal::Signal::SIGTERM,
        }
    }
}

pub mod signals {
    pub const INTERRUPT: super::ProcessSignal = super::ProcessSignal::Interrupt;
    pub const TERMINATE: super::ProcessSignal = super::ProcessSignal::Terminate;
}

struct StreamCapture {
    buffer: Mutex<Vec<u8>>,
    notify: Notify,
}

impl StreamCapture {
    fn new() -> Self {
        Self {
            buffer: Mutex::new(Vec::new()),
            notify: Notify::new(),
        }
    }

    fn append(&self, bytes: &[u8]) {
        self.buffer
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .extend_from_slice(bytes);
        self.notify.notify_waiters();
    }

    fn snapshot(&self) -> Vec<u8> {
        self.buffer
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    async fn wait_for(&self, needle: &[u8], count: usize, timeout: Duration) -> anyhow::Result<()> {
        let mut occurrences = OccurrenceCounter::new(needle);
        self.wait_for_match(
            |buffer| (occurrences.count_in(buffer) >= count).then_some(()),
            &String::from_utf8_lossy(needle),
            timeout,
        )
        .await
    }

    async fn wait_for_match<T>(
        &self,
        mut predicate: impl FnMut(&[u8]) -> Option<T>,
        description: &str,
        duration: Duration,
    ) -> anyhow::Result<T> {
        let waited = tokio::time::timeout(duration, async {
            loop {
                let notified = self.notify.notified();
                tokio::pin!(notified);
                notified.as_mut().enable();
                {
                    let buffer = self
                        .buffer
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    if let Some(value) = predicate(&buffer) {
                        return value;
                    }
                }
                notified.await;
            }
        })
        .await;
        waited.map_err(|_| {
            anyhow::anyhow!(
                "timed out waiting for {description:?}; captured: {:?}",
                String::from_utf8_lossy(&self.snapshot())
            )
        })
    }
}

struct OccurrenceCounter<'a> {
    needle: &'a [u8],
    scanned: usize,
    found: usize,
}

impl<'a> OccurrenceCounter<'a> {
    fn new(needle: &'a [u8]) -> Self {
        Self {
            needle,
            scanned: 0,
            found: 0,
        }
    }

    fn count_in(&mut self, growing_buffer: &[u8]) -> usize {
        while let Some(candidate) = growing_buffer
            .get(self.scanned..self.scanned + self.needle.len())
            .filter(|candidate| !candidate.is_empty())
        {
            if candidate == self.needle {
                self.found += 1;
                self.scanned += self.needle.len();
            } else {
                self.scanned += 1;
            }
        }
        self.found
    }
}

async fn drain_stream(
    title: String,
    mut reader: impl AsyncReadExt + Unpin,
    capture: Arc<StreamCapture>,
) {
    let mut chunk = [0u8; 4096];
    loop {
        match reader.read(&mut chunk).await {
            Ok(0) | Err(_) => {
                capture.notify.notify_waiters();
                return;
            }
            Ok(read) => {
                let bytes = chunk.get(..read).unwrap_or(&[]);
                show(&title, &String::from_utf8_lossy(bytes));
                capture.append(bytes);
            }
        }
    }
}

pub struct CliSession {
    guard: ChildGuard,
    stdin: Option<tokio::process::ChildStdin>,
    stderr: Arc<StreamCapture>,
    stdout: Arc<StreamCapture>,
}

pub struct CliOutcome {
    pub status: std::process::ExitStatus,
    pub stdout: String,
    pub stderr: String,
}

impl CliOutcome {
    pub fn success(&self) -> bool {
        self.status.success()
    }
}

impl CliSession {
    pub fn spawn(args: &[String], env: &[(String, String)]) -> anyhow::Result<Self> {
        let (program, rest) = args
            .split_first()
            .ok_or_else(|| anyhow::anyhow!("missing command program"))?;
        let mut command = tokio::process::Command::new(program);
        command
            .args(rest)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        for (key, value) in env {
            command.env(key, value);
        }
        Self::spawn_command(command)
    }

    pub fn spawn_command(mut command: tokio::process::Command) -> anyhow::Result<Self> {
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let (guard, _) = ChildGuard::spawn(command)?;
        Self::from_guard(guard)
    }

    fn from_guard(mut guard: ChildGuard) -> anyhow::Result<Self> {
        let id = guard.pid();
        let stdin = guard
            .child
            .stdin()
            .take()
            .ok_or_else(|| anyhow::anyhow!("stdin unavailable"))?;
        let stdout = guard
            .child
            .stdout()
            .take()
            .ok_or_else(|| anyhow::anyhow!("stdout unavailable"))?;
        let stderr = guard
            .child
            .stderr()
            .take()
            .ok_or_else(|| anyhow::anyhow!("stderr unavailable"))?;
        let stdout_capture = Arc::new(StreamCapture::new());
        let stderr_capture = Arc::new(StreamCapture::new());
        tokio::spawn(drain_stream(
            format!("{id} stdout"),
            stdout,
            Arc::clone(&stdout_capture),
        ));
        tokio::spawn(drain_stream(
            format!("{id} stderr"),
            stderr,
            Arc::clone(&stderr_capture),
        ));
        Ok(Self {
            guard,
            stdin: Some(stdin),
            stderr: stderr_capture,
            stdout: stdout_capture,
        })
    }

    pub fn pid(&self) -> u32 {
        self.guard.pid()
    }

    pub async fn send_line(&mut self, line: &str) -> anyhow::Result<()> {
        let stdin = self
            .stdin
            .as_mut()
            .ok_or_else(|| anyhow::anyhow!("stdin already closed"))?;
        show("sent", line);
        stdin.write_all(line.as_bytes()).await?;
        stdin.write_all(b"\n").await?;
        stdin.flush().await?;
        Ok(())
    }

    pub async fn write_raw(&mut self, bytes: &[u8]) -> anyhow::Result<()> {
        let stdin = self
            .stdin
            .as_mut()
            .ok_or_else(|| anyhow::anyhow!("stdin already closed"))?;
        stdin.write_all(bytes).await?;
        stdin.flush().await?;
        Ok(())
    }

    pub fn close_stdin(&mut self) {
        drop(self.stdin.take());
    }

    pub async fn wait_session_id(&self, timeout_secs: u64) -> anyhow::Result<uuid::Uuid> {
        self.stderr
            .wait_for_match(
                |buffer| {
                    let text = String::from_utf8_lossy(buffer);
                    text.split_inclusive('\n').find_map(|line| {
                        let value = line.strip_prefix("Session: ")?.strip_suffix('\n')?;
                        value.trim_end_matches('\r').parse().ok()
                    })
                },
                "complete logical session ID",
                Duration::from_secs(timeout_secs),
            )
            .await
    }

    pub async fn wait_stderr(
        &self,
        needle: &str,
        count: usize,
        timeout_secs: u64,
    ) -> anyhow::Result<()> {
        self.stderr
            .wait_for(needle.as_bytes(), count, Duration::from_secs(timeout_secs))
            .await
    }

    pub async fn wait_stdout(
        &self,
        needle: &str,
        count: usize,
        timeout_secs: u64,
    ) -> anyhow::Result<()> {
        self.stdout
            .wait_for(needle.as_bytes(), count, Duration::from_secs(timeout_secs))
            .await
    }

    pub fn stderr_so_far(&self) -> String {
        String::from_utf8_lossy(&self.stderr.snapshot()).into_owned()
    }

    pub fn stdout_so_far(&self) -> String {
        String::from_utf8_lossy(&self.stdout.snapshot()).into_owned()
    }

    pub fn interrupt(&self) {
        self.guard.signal(signals::INTERRUPT);
    }

    pub async fn wait_exit(mut self, timeout_secs: u64) -> anyhow::Result<CliOutcome> {
        drop(self.stdin.take());
        let status =
            match tokio::time::timeout(Duration::from_secs(timeout_secs), self.guard.child.wait())
                .await
            {
                Ok(status) => status?,
                Err(_) => {
                    self.guard.terminate().await;
                    anyhow::bail!(
                        "process did not exit within {timeout_secs}s; stderr: {}",
                        self.stderr_so_far()
                    );
                }
            };
        tokio::time::sleep(Duration::from_millis(120)).await;
        show("ended", &status.to_string());
        Ok(CliOutcome {
            status,
            stdout: self.stdout_so_far(),
            stderr: self.stderr_so_far(),
        })
    }

    pub async fn wait_exit_keep_stdin(mut self, timeout_secs: u64) -> anyhow::Result<CliOutcome> {
        let status =
            match tokio::time::timeout(Duration::from_secs(timeout_secs), self.guard.child.wait())
                .await
            {
                Ok(status) => status?,
                Err(_) => {
                    self.guard.terminate().await;
                    anyhow::bail!(
                        "process did not exit within {timeout_secs}s; stderr: {}",
                        self.stderr_so_far()
                    );
                }
            };
        tokio::time::sleep(Duration::from_millis(120)).await;
        show("ended", &status.to_string());
        Ok(CliOutcome {
            status,
            stdout: self.stdout_so_far(),
            stderr: self.stderr_so_far(),
        })
    }
}

pub async fn run_acpc(args: &[String], timeout_secs: u64) -> anyhow::Result<CliOutcome> {
    run_acpc_env(args, &[], timeout_secs).await
}

pub async fn run_acpc_env(
    args: &[String],
    env: &[(String, String)],
    timeout_secs: u64,
) -> anyhow::Result<CliOutcome> {
    let (program, rest) = args
        .split_first()
        .ok_or_else(|| anyhow::anyhow!("missing command program"))?;
    let mut command = tokio::process::Command::new(program);
    command
        .args(rest)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (key, value) in env {
        command.env(key, value);
    }
    let output = tokio::time::timeout(Duration::from_secs(timeout_secs), command.shown_output())
        .await
        .map_err(|_| anyhow::anyhow!("acpc run timed out after {timeout_secs}s"))??;
    Ok(CliOutcome {
        status: output.status,
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    })
}

pub fn acpc_args(data_dir: &Path) -> Vec<String> {
    vec![
        crate::resolve_acpc_bin().display().to_string(),
        "--data-dir".into(),
        data_dir.display().to_string(),
    ]
}

pub fn acpc_session_args(data_dir: &Path, harness: &str, workspace: &Path) -> Vec<String> {
    let mut args = acpc_args(data_dir);
    args.push("--harness".into());
    args.push(harness.into());
    args.push("--cwd".into());
    args.push(workspace.display().to_string());
    args
}

pub fn fd_count(pid: u32) -> Option<usize> {
    crate::process_control::fd_count(pid)
}

pub fn rss_bytes(pid: u32) -> Option<u64> {
    crate::process_control::rss_bytes(pid)
}

pub fn descendant_pids(pid: u32) -> Vec<u32> {
    crate::process_control::descendant_pids(pid)
}

pub async fn wait_for_path(path: &Path, timeout_secs: u64) -> anyhow::Result<()> {
    let deadline = Instant::now() + Duration::from_secs(timeout_secs);
    loop {
        if path.exists() {
            return Ok(());
        }
        if Instant::now() >= deadline {
            anyhow::bail!("timed out waiting for {}", path.display());
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

pub async fn wait_for_pid_exit(pid: u32, timeout_secs: u64) -> bool {
    let deadline = Instant::now() + Duration::from_secs(timeout_secs);
    while crate::process_alive(pid) {
        if Instant::now() >= deadline {
            return false;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    true
}

pub fn path_buf_string(path: &Path) -> String {
    path.display().to_string()
}

pub fn temp_path(dir: &Path, name: &str) -> PathBuf {
    dir.join(name)
}
