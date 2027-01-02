mod cpu_profile;
mod log_writer;
mod redact;
mod ring;
mod sink;
mod strings;
mod timings;
mod wire;

use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

use crate::failure::kind_of;

pub use cpu_profile::{
    CPU_PROFILE_SECONDS, LONGEST_CPU_PROFILE_SECONDS, SavedCpuProfile, finish_cpu_profile,
    start_cpu_profile,
};
pub use log_writer::finish_log;
pub use redact::{mask_secret_values, redact_json_value, redact_secrets, register_secret};
pub use ring::{REPORT_TAIL_LINES, StderrCapture};
pub use timings::{Operation, Timed, Timing, program_is_ready, program_starts};
pub use wire::WireTracer;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum LogLevel {
    Error = 0,
    Warn = 1,
    Info = 2,
    Debug = 3,
    Trace = 4,
}

impl LogLevel {
    pub fn parse(value: &str) -> Option<Self> {
        match value.to_ascii_lowercase().as_str() {
            "error" => Some(Self::Error),
            "warn" | "warning" => Some(Self::Warn),
            "info" => Some(Self::Info),
            "debug" => Some(Self::Debug),
            "trace" => Some(Self::Trace),
            _ => None,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Error => "error",
            Self::Warn => "warn",
            Self::Info => "info",
            Self::Debug => "debug",
            Self::Trace => "trace",
        }
    }
}

#[derive(Clone, Default)]
pub struct LogFields {
    pub session_id: Option<String>,
    pub worker: Option<String>,
    pub harness_id: Option<String>,
    pub details: Value,
    contents: Value,
}

impl LogFields {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn session(mut self, session_id: impl Into<String>) -> Self {
        self.session_id = Some(session_id.into());
        self
    }

    pub fn worker(mut self, worker: impl Into<String>) -> Self {
        self.worker = Some(worker.into());
        self
    }

    pub fn harness(mut self, harness_id: impl Into<String>) -> Self {
        self.harness_id = Some(harness_id.into());
        self
    }

    pub fn details(mut self, details: Value) -> Self {
        self.details = details;
        self
    }

    pub fn contents(mut self, contents: Value) -> Self {
        self.contents = contents;
        self
    }
}

struct Diagnostics {
    data_dir: Option<PathBuf>,
    logs_dir: Option<PathBuf>,
    verbose_level: Option<LogLevel>,
    log_file: Option<PathBuf>,
    trace_acp: bool,
    verbose_sink: Mutex<Option<sink::JsonlSink>>,
}

impl Diagnostics {
    fn open_in_logs_dir(&self, name: &str) -> Option<sink::JsonlSink> {
        sink::JsonlSink::open(&self.logs_dir.as_ref()?.join(name)).ok()
    }

    fn write_verbose_line(&self, line: &str) {
        let Ok(mut open) = self.verbose_sink.lock() else {
            return;
        };
        if open.is_none() {
            *open = match &self.log_file {
                Some(path) => sink::JsonlSink::open(path).ok(),
                None => self.open_in_logs_dir("acpc.jsonl"),
            };
        }
        if let Some(sink) = open.as_mut() {
            let _ = sink.write_line(line);
        }
    }
}

static DIAGNOSTICS: OnceLock<Diagnostics> = OnceLock::new();

pub struct DiagnosticsConfig {
    pub program: &'static str,
    pub data_dir: Option<PathBuf>,
    pub verbose_level: Option<LogLevel>,
    pub log_file: Option<PathBuf>,
    pub trace_acp: bool,
}

pub fn initialize(config: DiagnosticsConfig) {
    let diagnostics = Diagnostics {
        logs_dir: config.data_dir.as_ref().map(|folder| folder.join("logs")),
        data_dir: config.data_dir,
        verbose_level: config.verbose_level,
        log_file: config.log_file,
        trace_acp: config.trace_acp,
        verbose_sink: Mutex::new(None),
    };
    if let Some(logs_dir) = diagnostics.logs_dir.clone() {
        log_writer::start(logs_dir, config.program);
    }
    let _ = DIAGNOSTICS.set(diagnostics);
}

pub fn check_log_file(path: &Path) -> std::io::Result<()> {
    sink::JsonlSink::open(path).map(drop)
}

pub fn initialize_from_environment(
    program: &'static str,
    data_dir: Option<PathBuf>,
    log_file: Option<PathBuf>,
    trace_flag: bool,
) {
    let verbose_level = std::env::var("ACPC_LOG")
        .ok()
        .and_then(|value| LogLevel::parse(&value))
        .or_else(|| log_file.is_some().then_some(LogLevel::Debug));
    let trace_acp = trace_flag || std::env::var("ACPC_LOG_ACP").ok().as_deref() == Some("1");
    initialize(DiagnosticsConfig {
        program,
        data_dir,
        verbose_level,
        log_file,
        trace_acp,
    });
}

fn diagnostics() -> Option<&'static Diagnostics> {
    DIAGNOSTICS.get()
}

pub fn log(
    level: LogLevel,
    component: &str,
    event: &str,
    message: impl Into<String>,
    fields: &LogFields,
) {
    let Some(diagnostics) = diagnostics() else {
        return;
    };
    let is_verbose = diagnostics
        .verbose_level
        .is_some_and(|verbose| level <= verbose);
    let is_stored = level == LogLevel::Error && log_writer::stores_errors();
    if !is_verbose && !is_stored {
        return;
    }
    let message = redact_secrets(&message.into());
    let details = redact_json_value(&fields.details);
    if is_verbose {
        let details = with_contents(&details, &fields.contents);
        let entry = json!({
            "ts_ms": now_ms(),
            "level": level.label(),
            "component": component,
            "session_id": fields.session_id,
            "worker": fields.worker,
            "harness_id": fields.harness_id,
            "event": event,
            "message": message,
            "details": details,
        });
        diagnostics.write_verbose_line(&entry.to_string());
    }
    if is_stored {
        log_writer::record_error(component, event, &message, fields, details);
    }
}

fn with_contents(details: &Value, contents: &Value) -> Value {
    let Value::Object(contents) = redact_json_value(contents) else {
        return details.clone();
    };
    let mut all = details.as_object().cloned().unwrap_or_default();
    all.extend(contents);
    Value::Object(all)
}

pub fn log_error(component: &str, event: &str, message: impl Into<String>, fields: &LogFields) {
    log(LogLevel::Error, component, event, message, fields);
}

pub fn log_failure(
    component: &str,
    event: &str,
    what_failed: &str,
    error: &anyhow::Error,
    fields: LogFields,
) {
    let text = format!("{error:#}");
    let (reason, fields) = match kind_of(error) {
        Some(kind) => (
            kind.as_str().to_owned(),
            fields.contents(json!({"error": text})),
        ),
        None => (text, fields),
    };
    log_error(
        component,
        event,
        format!("{what_failed}: {reason}"),
        &fields,
    );
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| {
            i64::try_from(duration.as_millis()).unwrap_or(i64::MAX)
        })
}

pub(crate) fn wire_tracing_enabled() -> bool {
    diagnostics().is_some_and(|diagnostics| diagnostics.trace_acp)
}

pub fn propagated_environment() -> Vec<(String, String)> {
    let mut variables = Vec::new();
    if let Some(diagnostics) = diagnostics() {
        if let Some(data_dir) = &diagnostics.data_dir {
            variables.push((
                "ACPC_DATA_DIR".to_owned(),
                data_dir.to_string_lossy().into_owned(),
            ));
        }
        if let Some(level) = diagnostics.verbose_level {
            variables.push(("ACPC_LOG".to_owned(), level.label().to_owned()));
        }
        if diagnostics.trace_acp {
            variables.push(("ACPC_LOG_ACP".to_owned(), "1".to_owned()));
        }
    }
    variables
}

pub(crate) fn wire_logs_dir() -> Option<PathBuf> {
    let diagnostics = diagnostics()?;
    diagnostics.logs_dir.clone()
}
