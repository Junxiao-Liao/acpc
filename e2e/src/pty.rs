use std::io::{Read, Write};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use base64::Engine as _;
use portable_pty::{CommandBuilder, PtySize, native_pty_system};
use tokio::sync::Notify;

use crate::failure_details::show;
use crate::whole_frames::WholeFrameScreen;
use crate::windows_terminal_keys::write_like_a_windows_terminal;

const RAW_OUTPUT_TAIL_BYTES: usize = 2048;
const PAUSE_THAT_ENDS_A_FRAME: Duration = Duration::from_millis(80);
const PAUSES_BEFORE_A_SCREEN_COUNTS_AS_MOVING: usize = 4;

struct CursorQueryScanner {
    matched: usize,
}

impl CursorQueryScanner {
    fn new() -> Self {
        Self { matched: 0 }
    }

    fn feed(&mut self, bytes: &[u8]) -> usize {
        const QUERY: [u8; 4] = *b"\x1b[6n";
        let mut found = 0;
        for &byte in bytes {
            if byte == QUERY[self.matched] {
                self.matched += 1;
                if self.matched == QUERY.len() {
                    found += 1;
                    self.matched = 0;
                }
            } else {
                self.matched = usize::from(byte == b'\x1b');
            }
        }
        found
    }
}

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
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(payload)
        .ok()?;
    String::from_utf8(bytes).ok()
}

pub struct PtySession {
    screen: Arc<Mutex<WholeFrameScreen>>,
    tap: Arc<Mutex<Osc52Tap>>,
    capture: Arc<Mutex<Vec<u8>>>,
    tail: Arc<Mutex<Vec<u8>>>,
    notify: Arc<Notify>,
    writer: Arc<Mutex<Box<dyn Write + Send>>>,
    child: Mutex<Box<dyn portable_pty::Child + Send + Sync>>,
    started: Instant,
    master: Box<dyn portable_pty::MasterPty + Send>,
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
        show("start in a terminal", &format!("{program} {args:?}"));
        for (key, value) in env {
            command.env(key, value);
        }
        command.env("TERM", "xterm-256color");
        let child = pair.slave.spawn_command(command)?;
        drop(pair.slave);
        let reader = pair.master.try_clone_reader()?;
        let writer = Arc::new(Mutex::new(pair.master.take_writer()?));
        let screen = Arc::new(Mutex::new(WholeFrameScreen::new(rows, cols)));
        let tap = Arc::new(Mutex::new(Osc52Tap::new()));
        let capture = Arc::new(Mutex::new(Vec::new()));
        let tail = Arc::new(Mutex::new(Vec::new()));
        let notify = Arc::new(Notify::new());
        let inner = PtySession {
            screen: Arc::clone(&screen),
            tap: Arc::clone(&tap),
            capture: Arc::clone(&capture),
            tail: Arc::clone(&tail),
            notify: Arc::clone(&notify),
            writer: Arc::clone(&writer),
            child: Mutex::new(child),
            started: Instant::now(),
            master: pair.master,
        };
        let targets = PtyReaderTargets {
            screen,
            tap,
            capture,
            tail,
            notify,
            writer,
        };
        std::thread::spawn(move || run_pty_reader(reader, &targets));
        Ok(PtySessionHandle { inner })
    }
}

pub struct PtySessionHandle {
    inner: PtySession,
}

impl PtySessionHandle {
    pub fn write(&self, bytes: &[u8]) -> anyhow::Result<()> {
        show("typed", &format!("{:?}", String::from_utf8_lossy(bytes)));
        let mut writer = self
            .inner
            .writer
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if cfg!(windows) {
            write_like_a_windows_terminal(&mut *writer, &String::from_utf8_lossy(bytes))?;
            return Ok(());
        }
        writer.write_all(bytes)?;
        writer.flush()?;
        Ok(())
    }

    pub fn write_str(&self, text: &str) -> anyhow::Result<()> {
        self.write(text.as_bytes())
    }

    pub fn resize(&self, cols: u16, rows: u16) -> anyhow::Result<()> {
        show("resize the terminal", &format!("{cols}x{rows}"));
        self.inner
            .screen
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .resize(rows, cols);
        self.inner.master.resize(PtySize {
            rows,
            cols,
            pixel_width: 0,
            pixel_height: 0,
        })
    }

    pub fn screen_text(&self) -> String {
        self.inner
            .screen
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .text()
    }

    pub async fn finish_drawing(&self) {
        if !cfg!(windows) {
            return;
        }
        for _ in 0..PAUSES_BEFORE_A_SCREEN_COUNTS_AS_MOVING {
            let drawn = self.captured_length();
            tokio::time::sleep(PAUSE_THAT_ENDS_A_FRAME).await;
            if self.captured_length() == drawn {
                return;
            }
        }
    }

    fn captured_length(&self) -> usize {
        self.inner
            .capture
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .len()
    }

    fn child_status(&self) -> String {
        let mut child = self
            .inner
            .child
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        match child.try_wait() {
            Ok(Some(status)) => format!("exited {status:?}"),
            Ok(None) => "running".to_owned(),
            Err(error) => format!("status error: {error}"),
        }
    }

    pub fn diagnostic_report(&self) -> String {
        let (screen, cursor, (rows, columns)) = {
            let screen = self
                .inner
                .screen
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            (screen.text(), screen.cursor_position(), screen.size())
        };
        let capture_len = self.captured_length();
        let tail = self
            .inner
            .tail
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        let raw_tail: String = String::from_utf8_lossy(&tail).escape_default().collect();
        let numbered = screen
            .lines()
            .enumerate()
            .map(|(index, line)| format!("{:>4} {line}", index + 1))
            .collect::<Vec<_>>()
            .join("\n");
        format!(
            concat!(
                "pty diagnostics: size={}x{} cursor=(row {}, col {}) elapsed={:?} child={}",
                "\nnumbered screen:\n{}\nraw output tail (last {} of {} captured bytes):\n{}"
            ),
            columns,
            rows,
            cursor.0,
            cursor.1,
            self.inner.started.elapsed(),
            self.child_status(),
            numbered,
            tail.len(),
            capture_len,
            raw_tail
        )
    }

    pub fn captured_output(&self) -> Vec<u8> {
        self.inner
            .capture
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    pub fn clipboard_sequences(&self) -> Vec<CapturedClipboard> {
        self.inner
            .tap
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .sequences
            .iter()
            .map(|raw| {
                let text = String::from_utf8_lossy(raw).into_owned();
                let payload = text.split(';').nth(2).map_or_default(|part| {
                    part.trim_end_matches(['\x07', '\\', '\x1b']).to_owned()
                });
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
        show("wait for screen text", needle);
        let deadline = Instant::now() + Duration::from_secs(timeout_secs);
        loop {
            let notified = self.inner.notify.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            if self.screen_text().contains(needle) {
                self.finish_drawing().await;
                show("screen", &self.screen_text());
                return Ok(());
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                anyhow::bail!(
                    "timed out waiting for screen text {needle:?}\n{}",
                    self.diagnostic_report()
                );
            }
            if tokio::time::timeout(remaining, notified).await.is_err() {
                anyhow::bail!(
                    "timed out waiting for screen text {needle:?}\n{}",
                    self.diagnostic_report()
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
                "timed out waiting for clipboard copy after {previous} payloads\n{}",
                self.diagnostic_report()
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
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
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
                anyhow::bail!(
                    "pty child did not exit within {timeout_secs}s\n{}",
                    self.diagnostic_report()
                );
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

    pub fn pid(&self) -> Option<u32> {
        self.inner
            .child
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .process_id()
    }

    pub fn has_exited(&self) -> bool {
        let mut child = self
            .inner
            .child
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        matches!(child.try_wait(), Ok(Some(_)))
    }

    pub fn kill(&self) {
        let mut child = self
            .inner
            .child
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let _ = child.kill();
    }
}

impl Drop for PtySessionHandle {
    fn drop(&mut self) {
        show("terminal at the end", &self.diagnostic_report());
        self.kill();
    }
}

struct PtyReaderTargets {
    screen: Arc<Mutex<WholeFrameScreen>>,
    tap: Arc<Mutex<Osc52Tap>>,
    capture: Arc<Mutex<Vec<u8>>>,
    tail: Arc<Mutex<Vec<u8>>>,
    notify: Arc<Notify>,
    writer: Arc<Mutex<Box<dyn Write + Send>>>,
}

impl PtyReaderTargets {
    fn append_capture(&self, bytes: &[u8]) {
        let mut captured = self
            .capture
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if captured.len() < 16 * 1024 * 1024 {
            captured.extend_from_slice(bytes);
        }
    }

    fn append_tail(&self, bytes: &[u8]) {
        let mut tail = self
            .tail
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if bytes.len() >= RAW_OUTPUT_TAIL_BYTES {
            tail.clear();
            tail.extend_from_slice(&bytes[bytes.len() - RAW_OUTPUT_TAIL_BYTES..]);
        } else {
            tail.extend_from_slice(bytes);
            let overflow = tail.len().saturating_sub(RAW_OUTPUT_TAIL_BYTES);
            if overflow > 0 {
                tail.drain(..overflow);
            }
        }
    }

    fn process_screen(&self, bytes: &[u8], cursor_queries: usize) -> Option<String> {
        let mut screen = self
            .screen
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        screen.process(bytes);
        (cursor_queries > 0).then(|| {
            let (row, col) = screen.cursor_position();
            format!("\x1b[{};{}R", row + 1, col + 1).repeat(cursor_queries)
        })
    }

    fn answer_cursor_queries(&self, reply: &str) {
        let mut writer = self
            .writer
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let _ = writer.write_all(reply.as_bytes());
        let _ = writer.flush();
    }
}

fn run_pty_reader(mut reader: Box<dyn Read + Send>, targets: &PtyReaderTargets) {
    let mut query_scanner = CursorQueryScanner::new();
    let mut chunk = [0u8; 8192];
    while let Ok(read) = reader.read(&mut chunk)
        && read > 0
    {
        let bytes = &chunk[..read];
        let cursor_queries = query_scanner.feed(bytes);
        targets.append_capture(bytes);
        targets.append_tail(bytes);
        targets
            .tap
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .feed(bytes);
        if let Some(reply) = targets.process_screen(bytes, cursor_queries) {
            targets.answer_cursor_queries(&reply);
        }
        targets.notify.notify_waiters();
    }
    targets
        .screen
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .end_unfinished_frame();
    targets.notify.notify_waiters();
}
