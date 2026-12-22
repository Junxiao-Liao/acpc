use std::io::Write;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use portable_pty::{CommandBuilder, PtySize, native_pty_system};
use tokio::sync::Notify;

struct Osc52Tap {
    sequences: Vec<Vec<u8>>,
    current: Vec<u8>,
    prefix: u8,
    in_sequence: bool,
    escape_pending: bool,
}

impl Osc52Tap {
    fn new() -> Self {
        Self {
            sequences: Vec::new(),
            current: Vec::new(),
            prefix: 0,
            in_sequence: false,
            escape_pending: false,
        }
    }

    fn feed(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            if self.in_sequence {
                self.current.push(byte);
                if self.escape_pending {
                    if byte == b'\\' {
                        let sequence = std::mem::take(&mut self.current);
                        self.sequences.push(sequence);
                        self.in_sequence = false;
                    }
                    self.escape_pending = false;
                } else if byte == 0x07 {
                    let sequence = std::mem::take(&mut self.current);
                    self.sequences.push(sequence);
                    self.in_sequence = false;
                } else if byte == 0x1b {
                    self.escape_pending = true;
                }
                continue;
            }
            self.prefix = match (self.prefix, byte) {
                (0, 0x1b) => 1,
                (1, b']') => 2,
                (2, b'5') => 3,
                (3, b'2') => 4,
                (4, b';') => {
                    self.in_sequence = true;
                    self.current = vec![0x1b, b']', b'5', b'2', b';'];
                    0
                }
                (_, 0x1b) => 1,
                _ => 0,
            };
        }
    }
}

pub struct CapturedClipboard {
    pub raw_sequence: Vec<u8>,
    pub payload_base64: String,
}

impl CapturedClipboard {
    pub fn decoded(&self) -> Option<String> {
        decode_base64(&self.payload_base64)
    }
}

fn decode_base64(payload: &str) -> Option<String> {
    fn value_of(byte: u8) -> Option<u8> {
        match byte {
            b'A'..=b'Z' => Some(byte - b'A'),
            b'a'..=b'z' => Some(byte - b'a' + 26),
            b'0'..=b'9' => Some(byte - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }
    let mut bytes = Vec::new();
    let mut accumulator = 0u32;
    let mut bits = 0u32;
    for byte in payload.bytes().filter(|byte| *byte != b'=') {
        let value = value_of(byte)?;
        accumulator = (accumulator << 6) | u32::from(value);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            bytes.push((accumulator >> bits) as u8);
        }
    }
    String::from_utf8(bytes).ok()
}

pub struct PtySession {
    parser: Arc<Mutex<vt100::Parser>>,
    tap: Arc<Mutex<Osc52Tap>>,
    capture: Arc<Mutex<Vec<u8>>>,
    notify: Arc<Notify>,
    writer: Arc<Mutex<Box<dyn Write + Send>>>,
    child: Mutex<Box<dyn portable_pty::Child + Send + Sync>>,
    _master: Box<dyn portable_pty::MasterPty + Send>,
}

pub struct PtyOutcome {
    pub status: portable_pty::ExitStatus,
    pub screen: String,
    pub output: Vec<u8>,
}

pub const DEFAULT_COLS: u16 = 100;
pub const DEFAULT_ROWS: u16 = 30;

impl PtySession {
    pub fn spawn(
        program: &str,
        args: &[String],
        env: &[(String, String)],
        cwd: &std::path::Path,
    ) -> anyhow::Result<PtySessionHandle> {
        Self::spawn_sized(program, args, env, cwd, DEFAULT_COLS, DEFAULT_ROWS)
    }

    pub fn spawn_sized(
        program: &str,
        args: &[String],
        env: &[(String, String)],
        cwd: &std::path::Path,
        cols: u16,
        rows: u16,
    ) -> anyhow::Result<PtySessionHandle> {
        let system = native_pty_system();
        let pair = system.openpty(PtySize {
            rows,
            cols,
            pixel_width: 0,
            pixel_height: 0,
        })?;
        let mut command = CommandBuilder::new(program);
        command.args(args);
        command.cwd(cwd);
        for (key, value) in env {
            command.env(key, value);
        }
        command.env("TERM", "xterm-256color");
        let child = pair.slave.spawn_command(command)?;
        drop(pair.slave);
        let mut reader = pair.master.try_clone_reader()?;
        let writer = pair.master.take_writer()?;
        let parser = Arc::new(Mutex::new(vt100::Parser::new(
            nonzero(rows),
            nonzero(cols),
            2000,
        )));
        let tap = Arc::new(Mutex::new(Osc52Tap::new()));
        let capture = Arc::new(Mutex::new(Vec::new()));
        let notify = Arc::new(Notify::new());
        let inner = PtySession {
            parser: Arc::clone(&parser),
            tap: Arc::clone(&tap),
            capture: Arc::clone(&capture),
            notify: Arc::clone(&notify),
            writer: Arc::new(Mutex::new(writer)),
            child: Mutex::new(child),
            _master: pair.master,
        };
        std::thread::spawn(move || {
            let parser_task = Arc::clone(&parser);
            let tap_task = Arc::clone(&tap);
            let capture_task = Arc::clone(&capture);
            let notify_task = Arc::clone(&notify);
            let mut chunk = [0u8; 8192];
            loop {
                match reader.read(&mut chunk) {
                    Ok(0) => {
                        notify_task.notify_waiters();
                        return;
                    }
                    Ok(read) => {
                        let bytes = &chunk[..read];
                        let mut captured = capture_task
                            .lock()
                            .unwrap_or_else(|poisoned| poisoned.into_inner());
                        if captured.len() < 16 * 1024 * 1024 {
                            captured.extend_from_slice(bytes);
                        }
                        drop(captured);
                        tap_task
                            .lock()
                            .unwrap_or_else(|poisoned| poisoned.into_inner())
                            .feed(bytes);
                        parser_task
                            .lock()
                            .unwrap_or_else(|poisoned| poisoned.into_inner())
                            .process(bytes);
                        notify_task.notify_waiters();
                    }
                    Err(_) => {
                        notify_task.notify_waiters();
                        return;
                    }
                }
            }
        });
        Ok(PtySessionHandle { inner })
    }
}

pub struct PtySessionHandle {
    inner: PtySession,
}

impl PtySessionHandle {
    pub fn write(&self, bytes: &[u8]) -> anyhow::Result<()> {
        let mut writer = self
            .inner
            .writer
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        writer.write_all(bytes)?;
        writer.flush()?;
        Ok(())
    }

    pub fn write_str(&self, text: &str) -> anyhow::Result<()> {
        self.write(text.as_bytes())
    }

    pub fn screen_text(&self) -> String {
        self.inner
            .parser
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .screen()
            .contents()
    }

    pub fn captured_output(&self) -> Vec<u8> {
        self.inner
            .capture
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    pub fn clipboard_sequences(&self) -> Vec<CapturedClipboard> {
        self.inner
            .tap
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .sequences
            .iter()
            .map(|raw| {
                let text = String::from_utf8_lossy(raw).into_owned();
                let payload = text
                    .split(';')
                    .nth(2)
                    .map(|part| part.trim_end_matches(['\x07', '\\', '\x1b']).to_owned())
                    .unwrap_or_default();
                CapturedClipboard {
                    raw_sequence: raw.clone(),
                    payload_base64: payload,
                }
            })
            .collect()
    }

    pub fn clipboard_decoded(&self) -> Vec<String> {
        self.clipboard_sequences()
            .iter()
            .filter_map(|capture| decode_base64(&capture.payload_base64))
            .collect()
    }

    pub async fn wait_for_text(&self, needle: &str, timeout_secs: u64) -> anyhow::Result<()> {
        let deadline = Instant::now() + Duration::from_secs(timeout_secs);
        loop {
            let notified = self.inner.notify.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            if self.screen_text().contains(needle) {
                return Ok(());
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                anyhow::bail!(
                    "timed out waiting for screen text {needle:?}; screen:\n{}",
                    self.screen_text()
                );
            }
            if tokio::time::timeout(remaining, notified).await.is_err() {
                anyhow::bail!(
                    "timed out waiting for screen text {needle:?}; screen:\n{}",
                    self.screen_text()
                );
            }
        }
    }

    pub async fn wait_for_clipboard(&self, previous: usize) -> anyhow::Result<String> {
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                let notified = self.inner.notify.notified();
                tokio::pin!(notified);
                notified.as_mut().enable();
                if let Some(payload) = self.clipboard_decoded().into_iter().nth(previous) {
                    return payload;
                }
                notified.await;
            }
        })
        .await
        .map_err(|_| {
            anyhow::anyhow!(
                "timed out waiting for clipboard copy after {previous} payloads; screen:\n{}",
                self.screen_text()
            )
        })
    }

    pub async fn wait_exit(self, timeout_secs: u64) -> anyhow::Result<PtyOutcome> {
        let deadline = Instant::now() + Duration::from_secs(timeout_secs);
        let status = loop {
            let mut finished = None;
            let mut expired = false;
            {
                let mut child = self
                    .inner
                    .child
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                if let Some(status) = child.try_wait()? {
                    finished = Some(status);
                } else if Instant::now() >= deadline {
                    let _ = child.kill();
                    expired = true;
                }
            }
            if let Some(status) = finished {
                break status;
            }
            if expired {
                anyhow::bail!("pty child did not exit within {timeout_secs}s");
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        };
        tokio::time::sleep(Duration::from_millis(150)).await;
        Ok(PtyOutcome {
            status,
            screen: self.screen_text(),
            output: self.captured_output(),
        })
    }

    pub fn has_exited(&self) -> bool {
        let mut child = self
            .inner
            .child
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        matches!(child.try_wait(), Ok(Some(_)))
    }

    pub fn kill(&self) {
        let mut child = self
            .inner
            .child
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let _ = child.kill();
    }
}

impl Drop for PtySessionHandle {
    fn drop(&mut self) {
        self.kill();
    }
}

fn nonzero(value: u16) -> std::num::NonZero<u16> {
    match std::num::NonZero::new(value.max(1)) {
        Some(v) => v,
        None => unreachable!(),
    }
}
