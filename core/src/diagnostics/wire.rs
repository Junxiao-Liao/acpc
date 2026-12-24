use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};
use uuid::Uuid;

use super::redact::{redact_json_value, redact_secrets};
use super::sink::{JsonlSink, create_private_dirs};
use super::{wire_logs_dir, wire_tracing_enabled};

const MAX_WIRE_FILES: usize = 8;
const MAX_WIRE_TOTAL_BYTES: u64 = 64 * 1024 * 1024;
const MAX_WIRE_BYTES: u64 = MAX_WIRE_TOTAL_BYTES / (MAX_WIRE_FILES as u64);

pub struct WireTracer {
    inner: Arc<Mutex<WireState>>,
}

struct WireState {
    logs_dir: PathBuf,
    tag: String,
    sink: Option<JsonlSink>,
    session_id: Option<String>,
    bytes: u64,
    truncated: bool,
}

impl WireTracer {
    pub fn new() -> Option<Self> {
        if !wire_tracing_enabled() {
            return None;
        }
        let logs_dir = wire_logs_dir()?;
        Some(Self {
            inner: Arc::new(Mutex::new(WireState {
                logs_dir,
                tag: Uuid::new_v4().to_string(),
                sink: None,
                session_id: None,
                bytes: 0,
                truncated: false,
            })),
        })
    }

    pub fn bind_session(&self, session_id: &str) {
        let Ok(mut state) = self.inner.lock() else {
            return;
        };
        if state.session_id.is_some() || session_id.is_empty() {
            return;
        }
        state.session_id = Some(redact_secrets(session_id));
    }

    pub fn log_frame(&self, direction: &str, frame: &Value) {
        let Ok(mut state) = self.inner.lock() else {
            return;
        };
        if state.truncated {
            return;
        }
        if state.sink.is_none() {
            if create_private_dirs(&state.logs_dir).is_err() {
                return;
            }
            enforce_wire_file_caps(&state.logs_dir);
            let path = state.logs_dir.join(format!("acp-wire-{}.jsonl", state.tag));
            match JsonlSink::open_with_limit(&path, MAX_WIRE_BYTES) {
                Ok(sink) => state.sink = Some(sink),
                Err(_) => return,
            }
        }
        let redacted = redact_json_value(frame);
        let entry = json!({
            "ts_ms": super::now_ms(),
            "session_id": state.session_id,
            "direction": direction,
            "frame": redacted,
        });
        let Ok(line) = serde_json::to_string(&entry) else {
            return;
        };
        if state.bytes + line.len() as u64 > MAX_WIRE_BYTES {
            let marker = json!({
                "ts_ms": super::now_ms(),
                "session_id": state.session_id,
                "direction": "local",
                "frame": {"truncated": "wire trace size cap reached"},
            });
            if let Ok(marker_line) = serde_json::to_string(&marker)
                && let Some(sink) = state.sink.as_mut()
            {
                let _ = sink.write_line(&marker_line);
            }
            state.truncated = true;
            return;
        }
        if let Some(sink) = state.sink.as_mut()
            && sink.write_line(&line).is_ok()
        {
            state.bytes += line.len() as u64 + 1;
        }
    }
}

struct WireFile {
    path: PathBuf,
    bytes: u64,
    modified: SystemTime,
}

fn enforce_wire_file_caps(logs_dir: &Path) {
    let mut files = wire_files(logs_dir);
    files.sort_by(|left, right| {
        left.modified
            .cmp(&right.modified)
            .then_with(|| left.path.cmp(&right.path))
    });
    let mut total = files
        .iter()
        .fold(0_u64, |total, file| total.saturating_add(file.bytes));
    while files.len() >= MAX_WIRE_FILES
        || total.saturating_add(MAX_WIRE_BYTES) > MAX_WIRE_TOTAL_BYTES
    {
        if files.is_empty() {
            break;
        }
        let file = files.remove(0);
        let removed = match std::fs::remove_file(&file.path) {
            Ok(()) => true,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => true,
            Err(_) => false,
        };
        if !removed {
            break;
        }
        total = total.saturating_sub(file.bytes);
    }
}

fn wire_files(logs_dir: &Path) -> Vec<WireFile> {
    let Ok(entries) = std::fs::read_dir(logs_dir) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name();
            let matches = name
                .to_str()
                .is_some_and(|name| name.starts_with("acp-wire-") && name.ends_with(".jsonl"));
            if !matches {
                return None;
            }
            let metadata = entry.metadata().ok()?;
            if !metadata.is_file() {
                return None;
            }
            Some(WireFile {
                path: entry.path(),
                bytes: metadata.len(),
                modified: metadata.modified().unwrap_or(UNIX_EPOCH),
            })
        })
        .collect()
}
