use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

use super::redact::redact_json_value;
use super::sink::{JsonlSink, create_private_dirs};
use super::{wire_logs_dir, wire_tracing_enabled};

const MAX_WIRE_BYTES: u64 = 16 * 1024 * 1024;
static CONNECTION_COUNTER: AtomicU64 = AtomicU64::new(0);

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
        let counter = CONNECTION_COUNTER.fetch_add(1, Ordering::Relaxed);
        let tag = format!("pending-{}-{counter}", std::process::id());
        Some(Self {
            inner: Arc::new(Mutex::new(WireState {
                logs_dir,
                tag,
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
        state.session_id = Some(session_id.to_owned());
        if state.sink.is_none() {
            return;
        }
        let target = state.logs_dir.join(format!("acp-wire-{session_id}.jsonl"));
        let source = state.logs_dir.join(format!("acp-wire-{}.jsonl", state.tag));
        if source != target {
            let _ = std::fs::rename(&source, &target);
            if let Ok(sink) = JsonlSink::open(&target) {
                state.sink = Some(sink);
            }
        }
        state.tag = session_id.to_owned();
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
            let path = state.logs_dir.join(format!("acp-wire-{}.jsonl", state.tag));
            match JsonlSink::open(&path) {
                Ok(sink) => state.sink = Some(sink),
                Err(_) => return,
            }
        }
        let redacted = redact_json_value(frame);
        let entry = json!({
            "ts_ms": super::now_ms(),
            "direction": direction,
            "frame": redacted,
        });
        let Ok(line) = serde_json::to_string(&entry) else {
            return;
        };
        if state.bytes + line.len() as u64 > MAX_WIRE_BYTES {
            let marker = json!({
                "ts_ms": super::now_ms(),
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
