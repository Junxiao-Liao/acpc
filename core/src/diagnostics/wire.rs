use std::collections::BTreeSet;
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};
use uuid::Uuid;

use super::redact::{redact_json_value, redact_secrets};
use super::sink::{create_private_dirs, open_private_append};
use super::{wire_logs_dir, wire_tracing_enabled};

const MAX_WIRE_PART_BYTES: u64 = 32 * 1024 * 1024;
const MAX_WIRE_TOTAL_BYTES: u64 = 512 * 1024 * 1024;

static PARTS_BEING_WRITTEN: Mutex<BTreeSet<PathBuf>> = Mutex::new(BTreeSet::new());

pub struct WireTracer {
    inner: Arc<Mutex<WireState>>,
}

struct WireState {
    logs_dir: PathBuf,
    tag: String,
    session_id: Option<String>,
    parts: usize,
    part: Option<WirePart>,
}

struct WirePart {
    path: PathBuf,
    file: File,
    bytes: u64,
}

impl WirePart {
    fn create(logs_dir: &Path, tag: &str, number: usize) -> std::io::Result<Self> {
        create_private_dirs(logs_dir)?;
        make_room_for_a_part(logs_dir);
        let name = if number == 1 {
            format!("acp-wire-{tag}.jsonl")
        } else {
            format!("acp-wire-{tag}.{number}.jsonl")
        };
        let path = logs_dir.join(name);
        let file = open_private_append(&path)?;
        if let Ok(mut written) = PARTS_BEING_WRITTEN.lock() {
            written.insert(path.clone());
        }
        Ok(Self {
            path,
            file,
            bytes: 0,
        })
    }

    fn has_room_for(&self, bytes: u64) -> bool {
        self.bytes == 0 || self.bytes + bytes <= MAX_WIRE_PART_BYTES
    }
}

impl Drop for WirePart {
    fn drop(&mut self) {
        if let Ok(mut written) = PARTS_BEING_WRITTEN.lock() {
            written.remove(&self.path);
        }
    }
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
                session_id: None,
                parts: 0,
                part: None,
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
        let entry = json!({
            "ts_ms": super::now_ms(),
            "session_id": state.session_id,
            "direction": direction,
            "frame": redact_json_value(frame),
        });
        let _ = state.write(&format!("{entry}\n"));
    }
}

impl WireState {
    fn write(&mut self, line: &str) -> std::io::Result<()> {
        let bytes = line.len() as u64;
        let part = match self.part.take() {
            Some(part) if part.has_room_for(bytes) => part,
            full => {
                drop(full);
                self.parts += 1;
                WirePart::create(&self.logs_dir, &self.tag, self.parts)?
            }
        };
        let part = self.part.insert(part);
        part.file.write_all(line.as_bytes())?;
        part.bytes += bytes;
        Ok(())
    }
}

struct WireFile {
    path: PathBuf,
    bytes: u64,
    modified: SystemTime,
}

fn make_room_for_a_part(logs_dir: &Path) {
    let written = PARTS_BEING_WRITTEN
        .lock()
        .map_or_default(|written| written.clone());
    let mut files = wire_files(logs_dir);
    files.sort_by(|left, right| {
        left.modified
            .cmp(&right.modified)
            .then_with(|| left.path.cmp(&right.path))
    });
    let mut total: u64 = files.iter().map(|file| file.bytes).sum();
    for file in files.iter().filter(|file| !written.contains(&file.path)) {
        if total + MAX_WIRE_PART_BYTES <= MAX_WIRE_TOTAL_BYTES {
            return;
        }
        if std::fs::remove_file(&file.path).is_ok() {
            total -= file.bytes;
        }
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
