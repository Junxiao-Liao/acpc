use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use rust_i18n::t;

use super::redact::redact_secrets;
use super::strings::{PROCESS_EXITED_WITH_CODE, PROCESS_EXITED_WITHOUT_STATUS};

pub const RING_MAX_BYTES: usize = 32 * 1024;
pub const RING_MAX_LINES: usize = 100;
pub const REPORT_TAIL_LINES: usize = 20;
const MAX_LINE_BYTES: usize = 1024;

struct Ring {
    lines: VecDeque<String>,
    bytes: usize,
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
            })),
        }
    }

    pub fn push_line(&self, raw: &str) {
        let cleaned = sanitize_line(raw);
        if cleaned.is_empty() {
            return;
        }
        if let Ok(mut guard) = self.inner.lock() {
            guard.push(cleaned);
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
            .map(|guard| guard.lines.is_empty())
            .unwrap_or(true)
    }
}

fn sanitize_line(raw: &str) -> String {
    let stripped = strip_ansi(raw);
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

fn strip_ansi(input: &str) -> String {
    let mut output = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch != '\x1b' {
            output.push(ch);
            continue;
        }
        match chars.peek() {
            Some('[') => {
                chars.next();
                for inner in chars.by_ref() {
                    if ('\x40'..='\x7e').contains(&inner) {
                        break;
                    }
                }
            }
            Some(']') => {
                chars.next();
                let mut previous = '\0';
                for inner in chars.by_ref() {
                    if inner == '\x07' || (previous == '\x1b' && inner == '\\') {
                        break;
                    }
                    previous = inner;
                }
            }
            _ => {}
        }
    }
    output
}
