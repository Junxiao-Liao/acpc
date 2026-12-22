use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::Notify;

pub struct ChildGuard {
    child: tokio::process::Child,
}

impl ChildGuard {
    pub fn spawn(mut command: tokio::process::Command) -> anyhow::Result<(Self, u32)> {
        command.kill_on_drop(true);
        #[cfg(unix)]
        {
            command.process_group(0);
        }
        let child = command.spawn()?;
        let pid = child.id().unwrap_or(0);
        Ok((Self { child }, pid))
    }

    pub fn pid(&self) -> u32 {
        self.child.id().unwrap_or(0)
    }

    pub fn signal(&self, signal: ProcessSignal) {
        #[cfg(unix)]
        {
            let pid = self.child.id().unwrap_or(0);
            if pid != 0 {
                let _ = nix::sys::signal::killpg(
                    nix::unistd::Pid::from_raw(pid as i32),
                    signal.native(),
                );
            }
        }
        #[cfg(not(unix))]
        {
            let _ = signal;
        }
    }

    pub async fn terminate(&mut self) {
        #[cfg(unix)]
        {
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
            self.signal(ProcessSignal::Kill);
        }
        let _ = self.child.kill().await;
    }
}

impl Drop for ChildGuard {
    fn drop(&mut self) {
        #[cfg(unix)]
        {
            let pid = self.child.id().unwrap_or(0);
            if pid != 0 {
                let _ = nix::sys::signal::killpg(
                    nix::unistd::Pid::from_raw(pid as i32),
                    nix::sys::signal::Signal::SIGKILL,
                );
            }
        }
        let _ = self.child.start_kill();
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProcessSignal {
    Interrupt,
    Terminate,
    Kill,
}

impl ProcessSignal {
    #[cfg(unix)]
    fn native(self) -> nix::sys::signal::Signal {
        match self {
            Self::Interrupt => nix::sys::signal::Signal::SIGINT,
            Self::Terminate => nix::sys::signal::Signal::SIGTERM,
            Self::Kill => nix::sys::signal::Signal::SIGKILL,
        }
    }
}

pub mod signals {
    pub const INTERRUPT: super::ProcessSignal = super::ProcessSignal::Interrupt;
    pub const TERMINATE: super::ProcessSignal = super::ProcessSignal::Terminate;
    pub const KILL: super::ProcessSignal = super::ProcessSignal::Kill;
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
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .extend_from_slice(bytes);
        self.notify.notify_waiters();
    }

    fn snapshot(&self) -> Vec<u8> {
        self.buffer
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    async fn wait_for(&self, needle: &[u8], count: usize, timeout: Duration) -> anyhow::Result<()> {
        self.wait_for_match(
            |buffer| (count_occurrences(buffer, needle) >= count).then_some(()),
            &String::from_utf8_lossy(needle),
            timeout,
        )
        .await
    }

    async fn wait_for_match<T>(
        &self,
        predicate: impl Fn(&[u8]) -> Option<T>,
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
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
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

fn count_occurrences(haystack: &[u8], needle: &[u8]) -> usize {
    if needle.is_empty() || haystack.len() < needle.len() {
        return 0;
    }
    let mut count = 0;
    let mut index = 0;
    while index + needle.len() <= haystack.len() {
        if &haystack[index..index + needle.len()] == needle {
            count += 1;
            index += needle.len();
        } else {
            index += 1;
        }
    }
    count
}

async fn drain_stream(mut reader: impl AsyncReadExt + Unpin, capture: Arc<StreamCapture>) {
    let mut chunk = [0u8; 4096];
    loop {
        match reader.read(&mut chunk).await {
            Ok(0) | Err(_) => {
                capture.notify.notify_waiters();
                return;
            }
            Ok(read) => capture.append(&chunk[..read]),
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
        let mut command = tokio::process::Command::new(&args[0]);
        command
            .args(&args[1..])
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
        let stdin = guard
            .child
            .stdin
            .take()
            .ok_or_else(|| anyhow::anyhow!("stdin unavailable"))?;
        let stdout = guard
            .child
            .stdout
            .take()
            .ok_or_else(|| anyhow::anyhow!("stdout unavailable"))?;
        let stderr = guard
            .child
            .stderr
            .take()
            .ok_or_else(|| anyhow::anyhow!("stderr unavailable"))?;
        let stdout_capture = Arc::new(StreamCapture::new());
        let stderr_capture = Arc::new(StreamCapture::new());
        tokio::spawn(drain_stream(stdout, Arc::clone(&stdout_capture)));
        tokio::spawn(drain_stream(stderr, Arc::clone(&stderr_capture)));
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
    let mut command = tokio::process::Command::new(&args[0]);
    command
        .args(&args[1..])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (key, value) in env {
        command.env(key, value);
    }
    let output = tokio::time::timeout(Duration::from_secs(timeout_secs), command.output())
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

#[cfg(target_os = "linux")]
pub fn fd_count(pid: u32) -> Option<usize> {
    std::fs::read_dir(format!("/proc/{pid}/fd"))
        .ok()
        .map(|entries| entries.count())
}

#[cfg(not(target_os = "linux"))]
pub fn fd_count(_pid: u32) -> Option<usize> {
    None
}

#[cfg(target_os = "linux")]
pub fn rss_bytes(pid: u32) -> Option<u64> {
    let status = std::fs::read_to_string(format!("/proc/{pid}/status")).ok()?;
    for line in status.lines() {
        if let Some(rest) = line.strip_prefix("VmRSS:") {
            let kb: u64 = rest.trim().trim_end_matches("kB").trim().parse().ok()?;
            return Some(kb * 1024);
        }
    }
    None
}

#[cfg(not(target_os = "linux"))]
pub fn rss_bytes(_pid: u32) -> Option<u64> {
    None
}

#[cfg(target_os = "linux")]
pub fn descendant_pids(pid: u32) -> Vec<u32> {
    let mut parents = std::collections::HashMap::new();
    if let Ok(entries) = std::fs::read_dir("/proc") {
        for entry in entries.flatten() {
            let name = entry.file_name();
            let Some(child_pid) = name.to_str().and_then(|text| text.parse::<u32>().ok()) else {
                continue;
            };
            if let Ok(stat) = std::fs::read_to_string(format!("/proc/{child_pid}/stat")) {
                let parts: Vec<&str> = stat.split_whitespace().collect();
                if let Some(parent) = parts.get(3).and_then(|text| text.parse::<u32>().ok()) {
                    parents.insert(child_pid, parent);
                }
            }
        }
    }
    let mut result = Vec::new();
    let mut frontier = vec![pid];
    while let Some(root) = frontier.pop() {
        for (child, parent) in &parents {
            if *parent == root && !result.contains(child) {
                result.push(*child);
                frontier.push(*child);
            }
        }
    }
    result
}

#[cfg(not(target_os = "linux"))]
pub fn descendant_pids(_pid: u32) -> Vec<u32> {
    Vec::new()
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
