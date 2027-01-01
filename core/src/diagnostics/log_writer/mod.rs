mod old_error_files;
mod pending;
mod texts;

use std::path::PathBuf;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::Duration;

use anyhow::{Context, anyhow};
use rust_i18n::t;
use serde_json::Value;
use tokio::runtime::Handle;
use tokio::sync::{mpsc, oneshot};
use tokio::time::{Instant, sleep_until, timeout};

use super::strings::CPU_PROFILE_WITHOUT_LOG;
use super::timings::{milliseconds_since_the_start, program_was_ready};
use super::{LogFields, now_ms};
use crate::db::log_database::{CpuProfile, ErrorRecord, ProgramRun, SlowOperation};
use crate::db::{create_private_file, log_database};
use old_error_files::remove_old_error_files;
use pending::PendingRecords;

const WAITING_RECORDS: usize = 256;
const WRITE_INTERVAL: Duration = Duration::from_secs(60);
const ERRORS_ARE_COLLECTED_FOR: Duration = Duration::from_secs(1);
const INTERVAL_WITH_ERRORS: Duration = Duration::from_secs(2);
const LONGEST_LAST_WRITE: Duration = Duration::from_millis(250);
const LONGEST_LAST_WRITE_WITH_ERRORS: Duration = Duration::from_secs(1);

enum Message {
    Error(Box<ErrorRecord>),
    Slow(Box<SlowOperation>),
    CpuProfile(Box<CpuProfile>, oneshot::Sender<anyhow::Result<PathBuf>>),
    WriteTheEnd(oneshot::Sender<()>),
}

static WRITER: OnceLock<mpsc::Sender<Message>> = OnceLock::new();
static DROPPED: AtomicI64 = AtomicI64::new(0);

pub(super) fn start(logs_dir: PathBuf, program: &'static str) {
    let Ok(runtime) = Handle::try_current() else {
        return;
    };
    let (sender, messages) = mpsc::channel(WAITING_RECORDS);
    if WRITER.set(sender).is_ok() {
        drop(runtime.spawn(LogWriter::new(logs_dir, program).run(messages)));
    }
}

pub(super) fn stores_errors() -> bool {
    WRITER.get().is_some()
}

pub(super) fn record_error(
    component: &str,
    event: &str,
    message: &str,
    fields: &LogFields,
    details: Value,
) {
    let now = now_ms();
    send(Message::Error(Box::new(ErrorRecord {
        component: component.to_owned(),
        event: texts::short_event(event),
        message: texts::short_message(message),
        session_id: fields.session_id.clone(),
        details: texts::short_details(fields, details),
        first_at_ms: now,
        last_at_ms: now,
        times: 1,
    })));
}

pub(super) fn record_slow_operation(operation: SlowOperation) {
    send(Message::Slow(Box::new(operation)));
}

fn send(message: Message) {
    if let Some(writer) = WRITER.get()
        && writer.try_send(message).is_err()
    {
        DROPPED.fetch_add(1, Ordering::Relaxed);
    }
}

pub(super) async fn save_cpu_profile(profile: CpuProfile) -> anyhow::Result<PathBuf> {
    let without_log = || t!(CPU_PROFILE_WITHOUT_LOG).into_owned();
    let writer = WRITER.get().with_context(without_log)?;
    let (saved, is_saved) = oneshot::channel();
    writer
        .send(Message::CpuProfile(Box::new(profile), saved))
        .await
        .map_err(|_| anyhow!(without_log()))?;
    is_saved.await.with_context(without_log)?
}

pub async fn finish_log() {
    let Some(writer) = WRITER.get() else {
        return;
    };
    let _ = timeout(LONGEST_LAST_WRITE_WITH_ERRORS, async {
        let (written, is_written) = oneshot::channel();
        if writer.send(Message::WriteTheEnd(written)).await.is_ok() {
            let _ = is_written.await;
        }
    })
    .await;
}

struct LogWriter {
    logs_dir: PathBuf,
    run: ProgramRun,
    pending: PendingRecords,
    last_attempt: Instant,
    next_attempt: Instant,
    has_written: bool,
}

impl LogWriter {
    fn new(logs_dir: PathBuf, program: &'static str) -> Self {
        let now = Instant::now();
        Self {
            logs_dir,
            run: ProgramRun {
                id: uuid::Uuid::new_v4().to_string(),
                program,
                version: env!("CARGO_PKG_VERSION"),
                platform: format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH),
                process_id: i64::from(std::process::id()),
                started_at_ms: now_ms() - milliseconds_since_the_start(),
            },
            pending: PendingRecords::default(),
            last_attempt: now,
            next_attempt: now + WRITE_INTERVAL,
            has_written: false,
        }
    }

    async fn run(mut self, mut messages: mpsc::Receiver<Message>) {
        loop {
            let message = tokio::select! {
                biased;
                () = sleep_until(self.next_attempt) => None,
                message = messages.recv() => match message {
                    Some(message) => Some(message),
                    None => return,
                },
            };
            match message {
                None => drop(self.write(None, None).await),
                Some(Message::Error(error)) => {
                    self.pending.add_error(*error);
                    let soon = (Instant::now() + ERRORS_ARE_COLLECTED_FOR)
                        .max(self.last_attempt + INTERVAL_WITH_ERRORS);
                    self.next_attempt = self.next_attempt.min(soon);
                }
                Some(Message::Slow(slow)) => self.pending.add_slow_operation(*slow),
                Some(Message::CpuProfile(profile, saved)) => {
                    let written = self.write(None, Some(&profile)).await;
                    let _ = saved.send(written.map(|()| self.database()));
                }
                Some(Message::WriteTheEnd(written)) => {
                    self.write_the_end().await;
                    let _ = written.send(());
                }
            }
        }
    }

    async fn write_the_end(&mut self) {
        let longest = if self.pending.errors().is_empty() {
            LONGEST_LAST_WRITE
        } else {
            LONGEST_LAST_WRITE_WITH_ERRORS
        };
        let _ = timeout(longest, self.write(Some(now_ms()), None)).await;
    }

    fn database(&self) -> PathBuf {
        self.logs_dir.join("log.db")
    }

    async fn write(
        &mut self,
        ended_at_ms: Option<i64>,
        cpu_profile: Option<&CpuProfile>,
    ) -> anyhow::Result<()> {
        let mut saved = Ok(());
        if program_was_ready() {
            self.pending.take_timings(now_ms());
        }
        let has_new_records = !self.pending.is_empty() || cpu_profile.is_some();
        if has_new_records || (self.has_written && ended_at_ms.is_some()) {
            let dropped = DROPPED.load(Ordering::Relaxed);
            saved = self.save(ended_at_ms, dropped, cpu_profile).await;
            if saved.is_ok() {
                self.pending.clear();
                self.has_written = true;
            }
        }
        self.last_attempt = Instant::now();
        self.next_attempt = self.last_attempt + WRITE_INTERVAL;
        saved
    }

    async fn save(
        &self,
        ended_at_ms: Option<i64>,
        dropped: i64,
        cpu_profile: Option<&CpuProfile>,
    ) -> anyhow::Result<()> {
        let path = self.database();
        crate::private_fs::create_private_dir_all(&self.logs_dir)?;
        if !self.has_written {
            remove_old_error_files(&self.logs_dir);
        }
        create_private_file(&path)?;
        let hourly_timings = self.pending.hourly_timings();
        log_database::save(
            &path,
            &log_database::LogRecords {
                run: &self.run,
                now_ms: now_ms(),
                ended_at_ms,
                dropped_records: dropped.saturating_add(self.pending.dropped()),
                errors: self.pending.errors(),
                hourly_timings: &hourly_timings,
                slow_operations: self.pending.slow_operations(),
                cpu_profile,
            },
        )
        .await
    }
}
