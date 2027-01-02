use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use portable_pty::{CommandBuilder, PtySize, native_pty_system};
use tokio::sync::Notify;

use crate::failure_details::show;
use crate::terminal::clipboard::{CapturedClipboard, Osc52Tap};
use crate::terminal::whole_frames::WholeFrameScreen;
use crate::terminal::windows_terminal_keys::write_like_a_windows_terminal;
use crate::waiting::{LONGEST_WAIT, at_least_the_longest_wait};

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

pub struct PtySession {
    screen: Arc<Mutex<WholeFrameScreen>>,
    tap: Arc<Mutex<Osc52Tap>>,
    capture: Arc<Mutex<Vec<u8>>>,
    tail: Arc<Mutex<Vec<u8>>>,
    notify: Arc<Notify>,
    output_ended: Arc<AtomicBool>,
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
        let output_ended = Arc::new(AtomicBool::new(false));
        let inner = PtySession {
            screen: Arc::clone(&screen),
            tap: Arc::clone(&tap),
            capture: Arc::clone(&capture),
            tail: Arc::clone(&tail),
            notify: Arc::clone(&notify),
            output_ended: Arc::clone(&output_ended),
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
            output_ended,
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
            .captured()
    }

    pub fn clipboard_decoded(&self) -> Vec<String> {
        self.clipboard_sequences()
            .iter()
            .filter_map(CapturedClipboard::decoded)
            .collect()
    }

    async fn wait_for_output<T>(
        &self,
        awaited: &str,
        longest: Duration,
        look: impl AsyncFn() -> Option<T>,
    ) -> anyhow::Result<T> {
        let deadline = Instant::now() + longest;
        loop {
            let notified = self.inner.notify.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            if let Some(found) = look().await {
                return Ok(found);
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() || tokio::time::timeout(remaining, notified).await.is_err() {
                anyhow::bail!(
                    "timed out waiting for {awaited}\n{}",
                    self.diagnostic_report()
                );
            }
        }
    }

    pub async fn wait_for_text(&self, needle: &str, timeout_secs: u64) -> anyhow::Result<()> {
        show("wait for screen text", needle);
        let longest = at_least_the_longest_wait(timeout_secs);
        self.wait_for_output(&format!("screen text {needle:?}"), longest, async || {
            self.screen_text().contains(needle).then_some(())
        })
        .await?;
        self.finish_drawing().await;
        show("screen", &self.screen_text());
        Ok(())
    }

    pub async fn wait_until_screen(
        &self,
        awaited: &str,
        holds: impl Fn(&str) -> bool,
    ) -> anyhow::Result<String> {
        self.wait_until_screen_within(LONGEST_WAIT, awaited, holds)
            .await
    }

    pub(crate) async fn wait_until_screen_within(
        &self,
        longest: Duration,
        awaited: &str,
        holds: impl Fn(&str) -> bool,
    ) -> anyhow::Result<String> {
        show("wait until the screen shows", awaited);
        let screen = self
            .wait_for_output(awaited, longest, async || {
                if !holds(&self.screen_text()) {
                    return None;
                }
                self.finish_drawing().await;
                Some(self.screen_text()).filter(|screen| holds(screen))
            })
            .await?;
        show("screen", &screen);
        Ok(screen)
    }

    pub async fn wait_for_clipboard(&self, previous: usize) -> anyhow::Result<String> {
        let awaited = format!("a clipboard copy after {previous} payloads");
        self.wait_for_output(&awaited, LONGEST_WAIT, async || {
            self.clipboard_decoded().into_iter().nth(previous)
        })
        .await
    }

    pub async fn wait_exit(self, timeout_secs: u64) -> anyhow::Result<PtyOutcome> {
        let longest = at_least_the_longest_wait(timeout_secs);
        let deadline = Instant::now() + longest;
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
                    "pty child did not exit within {longest:?}\n{}",
                    self.diagnostic_report()
                );
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        };
        self.read_the_last_output().await?;
        Ok(PtyOutcome {
            status,
            screen: self.screen_text(),
            output: self.captured_output(),
        })
    }

    async fn read_the_last_output(&self) -> anyhow::Result<()> {
        if cfg!(windows) {
            self.finish_drawing().await;
            return Ok(());
        }
        self.wait_for_output("the end of the terminal output", LONGEST_WAIT, async || {
            self.inner
                .output_ended
                .load(Ordering::Acquire)
                .then_some(())
        })
        .await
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
    output_ended: Arc<AtomicBool>,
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
    targets.output_ended.store(true, Ordering::Release);
    targets.notify.notify_waiters();
}
