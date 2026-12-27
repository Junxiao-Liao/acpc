use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use rust_i18n::t;
use tokio::time::Instant;

use super::redact::redact_secrets;
use super::strings::{PROCESS_EXITED_WITH_CODE, PROCESS_EXITED_WITHOUT_STATUS};

pub(super) const RING_MAX_BYTES: usize = 32 * 1024;
pub(super) const RING_MAX_LINES: usize = 100;
pub const REPORT_TAIL_LINES: usize = 20;
const MAX_LINE_BYTES: usize = 1024;

struct Ring {
    lines: VecDeque<String>,
    bytes: usize,
    last_line_at: Option<Instant>,
}

impl Ring {
    fn push(&mut self, line: String) {
        self.bytes += line.len() + 1;
        self.lines.push_back(line);
        while self.lines.len() > RING_MAX_LINES || self.bytes > RING_MAX_BYTES {
            if let Some(removed) = self.lines.pop_front() {
                self.bytes = self.bytes.saturating_sub(removed.len() + 1);
            } else {
                break;
            }
        }
    }
}

#[derive(Clone)]
pub struct StderrCapture {
    inner: Arc<Mutex<Ring>>,
}

impl Default for StderrCapture {
    fn default() -> Self {
        Self::new()
    }
}

impl StderrCapture {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(Mutex::new(Ring {
                lines: VecDeque::new(),
                bytes: 0,
                last_line_at: None,
            })),
        }
    }

    pub(crate) fn last_line_at(&self) -> Option<Instant> {
        let guard = self.inner.lock().ok()?;
        guard.last_line_at
    }

    pub fn push_line(&self, raw: &str) {
        let cleaned = sanitize_line(raw);
        if cleaned.is_empty() {
            return;
        }
        if let Ok(mut guard) = self.inner.lock() {
            guard.push(cleaned);
            guard.last_line_at = Some(Instant::now());
        }
    }

    pub fn note_exit(&self, status: Option<i32>) {
        let line = match status {
            Some(code) => t!(PROCESS_EXITED_WITH_CODE, code = code).to_string(),
            None => t!(PROCESS_EXITED_WITHOUT_STATUS).to_string(),
        };
        if let Ok(mut guard) = self.inner.lock() {
            guard.push(line);
        }
    }

    pub fn tail(&self, max_lines: usize) -> String {
        let Ok(guard) = self.inner.lock() else {
            return String::new();
        };
        let skip = guard.lines.len().saturating_sub(max_lines);
        guard
            .lines
            .iter()
            .skip(skip)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    }

    pub fn is_empty(&self) -> bool {
        self.inner
            .lock()
            .map_or(true, |guard| guard.lines.is_empty())
    }
}

fn sanitize_line(raw: &str) -> String {
    let stripped = strip_ansi_escapes::strip_str(raw);
    let filtered: String = stripped
        .chars()
        .map(|ch| {
            if ch.is_control() && ch != '\t' {
                ' '
            } else {
                ch
            }
        })
        .collect();
    let trimmed = filtered.trim_end();
    let redacted = redact_secrets(trimmed);
    if redacted.len() > MAX_LINE_BYTES {
        let mut end = MAX_LINE_BYTES;
        while !redacted.is_char_boundary(end) {
            end -= 1;
        }
        format!("{}…", &redacted[..end])
    } else {
        redacted
    }
}
