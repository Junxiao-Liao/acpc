use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::Notify;

use crate::failure_details::show;

pub struct InteractiveRun {
    child: Box<dyn process_wrap::tokio::ChildWrapper>,
    stdin: Option<tokio::process::ChildStdin>,
    stdout: Arc<Mutex<Vec<u8>>>,
    stderr: Arc<Mutex<Vec<u8>>>,
    notify: Arc<Notify>,
}

impl InteractiveRun {
    pub fn spawn(mut command: tokio::process::Command) -> anyhow::Result<Self> {
        command
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped());
        show("start", &format!("{:?}", command.as_std()));
        let mut wrapped = crate::process_control::wrapped_command(command);
        let mut child = wrapped.spawn()?;
        let stdin = child.stdin().take();
        let stdout_pipe = child.stdout().take();
        let stderr_pipe = child.stderr().take();
        let stdout = Arc::new(Mutex::new(Vec::new()));
        let stderr = Arc::new(Mutex::new(Vec::new()));
        let notify = Arc::new(Notify::new());
        if let Some(pipe) = stdout_pipe {
            spawn_reader("stdout", pipe, Arc::clone(&stdout), Arc::clone(&notify));
        }
        if let Some(pipe) = stderr_pipe {
            spawn_reader("stderr", pipe, Arc::clone(&stderr), Arc::clone(&notify));
        }
        Ok(Self {
            child,
            stdin,
            stdout,
            stderr,
            notify,
        })
    }

    pub async fn write_line(&mut self, line: &str) -> anyhow::Result<()> {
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

    pub async fn write_str(&mut self, text: &str) -> anyhow::Result<()> {
        let stdin = self
            .stdin
            .as_mut()
            .ok_or_else(|| anyhow::anyhow!("stdin already closed"))?;
        show("sent", text);
        stdin.write_all(text.as_bytes()).await?;
        stdin.flush().await?;
        Ok(())
    }

    pub fn close_stdin(&mut self) {
        self.stdin.take();
    }

    pub fn stderr_text(&self) -> String {
        let bytes = self
            .stderr
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        String::from_utf8_lossy(&bytes).into_owned()
    }

    pub fn stdout_text(&self) -> String {
        let bytes = self
            .stdout
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        String::from_utf8_lossy(&bytes).into_owned()
    }

    pub fn stderr_count(&self, needle: &str) -> usize {
        self.stderr_text().matches(needle).count()
    }

    pub async fn wait_stderr_count(
        &self,
        needle: &str,
        count: usize,
        timeout_secs: u64,
    ) -> anyhow::Result<()> {
        let deadline = Instant::now() + Duration::from_secs(timeout_secs);
        loop {
            if self.stderr_count(needle) >= count {
                return Ok(());
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                anyhow::bail!(
                    "timed out waiting for {count}x {needle:?} in stderr: {}",
                    self.stderr_text()
                );
            }
            let _ = tokio::time::timeout(
                remaining.min(Duration::from_millis(100)),
                self.notify.notified(),
            )
            .await;
        }
    }

    pub async fn wait_stdout_text(&self, needle: &str, timeout_secs: u64) -> anyhow::Result<()> {
        let deadline = Instant::now() + Duration::from_secs(timeout_secs);
        loop {
            if self.stdout_text().contains(needle) {
                return Ok(());
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                anyhow::bail!(
                    "timed out waiting for {needle:?} in stdout: {}",
                    self.stdout_text()
                );
            }
            let _ = tokio::time::timeout(
                remaining.min(Duration::from_millis(100)),
                self.notify.notified(),
            )
            .await;
        }
    }

    #[cfg(unix)]
    pub fn send_sigint(&self) {
        if self.child.id().is_some() {
            let _ = self.child.signal(nix::sys::signal::Signal::SIGINT as i32);
        }
    }

    #[cfg(unix)]
    pub fn send_sigterm(&self) {
        if self.child.id().is_some() {
            let _ = self.child.signal(nix::sys::signal::Signal::SIGTERM as i32);
        }
    }

    pub async fn wait_exit(&mut self, timeout_secs: u64) -> anyhow::Result<Option<i32>> {
        let result =
            tokio::time::timeout(Duration::from_secs(timeout_secs), self.child.wait()).await;
        match result {
            Ok(Ok(status)) => Ok(status.code()),
            Ok(Err(error)) => anyhow::bail!("wait failed: {error}"),
            Err(_) => {
                let _ = self.child.start_kill();
                let _ = self.child.wait().await;
                anyhow::bail!(
                    "process timed out after {timeout_secs}s; stdout: {} stderr: {}",
                    self.stdout_text(),
                    self.stderr_text()
                )
            }
        }
    }

    pub async fn kill(&mut self) {
        let _ = self.child.start_kill();
        let _ = self.child.wait().await;
    }
}

fn spawn_reader(
    title: &'static str,
    mut pipe: impl AsyncReadExt + Unpin + Send + 'static,
    sink: Arc<Mutex<Vec<u8>>>,
    notify: Arc<Notify>,
) {
    tokio::spawn(async move {
        let mut buffer = [0u8; 4096];
        loop {
            match pipe.read(&mut buffer).await {
                Ok(0) | Err(_) => {
                    notify.notify_waiters();
                    return;
                }
                Ok(count) => {
                    let bytes = buffer.get(..count).unwrap_or(&[]);
                    show(title, &String::from_utf8_lossy(bytes));
                    sink.lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .extend_from_slice(bytes);
                    notify.notify_waiters();
                }
            }
        }
    });
}

pub async fn wait_for_file(path: &std::path::Path, timeout_secs: u64) -> anyhow::Result<()> {
    let deadline = Instant::now() + Duration::from_secs(timeout_secs);
    loop {
        if path.exists() {
            return Ok(());
        }
        if Instant::now() >= deadline {
            anyhow::bail!("timed out waiting for file {}", path.display());
        }
        tokio::time::sleep(Duration::from_millis(15)).await;
    }
}

pub async fn wait_for_file_content(
    path: &std::path::Path,
    needle: &str,
    timeout_secs: u64,
) -> anyhow::Result<String> {
    let deadline = Instant::now() + Duration::from_secs(timeout_secs);
    loop {
        if let Ok(text) = std::fs::read_to_string(path)
            && text.contains(needle)
        {
            return Ok(text);
        }
        if Instant::now() >= deadline {
            anyhow::bail!("timed out waiting for {needle:?} in {}", path.display());
        }
        tokio::time::sleep(Duration::from_millis(15)).await;
    }
}
