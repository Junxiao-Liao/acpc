use std::io::Write;
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

use acpc_core::diagnostics::{LogFields, LogLevel, log, redact_secrets};
use rust_i18n::t;
use tokio::sync::{mpsc, oneshot};

use crate::cloud_catalog::server_records::ServerRecords;
use crate::cloud_catalog::server_records::log_entries::NewLogEntry;
use crate::strings::FAILED_BECAUSE;

const WAITING_ENTRIES: usize = 1024;
const LONGEST_DETAILS: usize = 4 * 1024;

enum Message {
    Write(NewLogEntry),
    TellWhenWritten(oneshot::Sender<()>),
}

static WRITER: OnceLock<mpsc::Sender<Message>> = OnceLock::new();

pub(crate) fn keep_in(records: ServerRecords) {
    let (sender, mut messages) = mpsc::channel(WAITING_ENTRIES);
    if WRITER.set(sender).is_err() {
        return;
    }
    tokio::spawn(async move {
        while let Some(message) = messages.recv().await {
            match message {
                Message::Write(entry) => {
                    let _ = records.add_log_entry(entry).await;
                }
                Message::TellWhenWritten(written) => {
                    let _ = written.send(());
                }
            }
        }
    });
}

pub(crate) async fn finish_writing() {
    let Some(writer) = WRITER.get() else {
        return;
    };
    let (written, all_written) = oneshot::channel();
    if writer.send(Message::TellWhenWritten(written)).await.is_ok() {
        let _ = all_written.await;
    }
}

fn write(level: LogLevel, text: &str, details: &str) {
    log(level, "server", text, details, &LogFields::new());
    keep(level, text, details);
}

fn keep(level: LogLevel, text: &str, details: &str) {
    let Some(writer) = WRITER.get() else {
        return;
    };
    let details = redact_secrets(details.trim());
    let end = details.floor_char_boundary(LONGEST_DETAILS);
    let since_1970 = SystemTime::now().duration_since(UNIX_EPOCH);
    let _ = writer.try_send(Message::Write(NewLogEntry {
        at_ms: since_1970.map_or(0, |time| time.as_millis() as i64),
        level: match level {
            LogLevel::Error => "error",
            LogLevel::Warn => "warning",
            _ => "info",
        },
        text: redact_secrets(text),
        details: details.get(..end).unwrap_or_default().to_owned(),
    }));
}

pub(crate) fn write_event(text: &str) {
    write(LogLevel::Info, text, "");
}

pub(crate) fn write_warning(text: &str, details: &str) {
    write(LogLevel::Warn, text, details);
}

pub(crate) fn write_failure(failure: &str, reason: &str) {
    write(LogLevel::Error, failure, reason);
    let line = redact_secrets(&t!(FAILED_BECAUSE, failure = failure, reason = reason));
    let _ = writeln!(std::io::stderr(), "{line}");
}

pub(crate) fn keep_failure(failure: &str, reason: &str) {
    keep(LogLevel::Error, failure, reason);
}
