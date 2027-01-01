use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use super::log_writer::record_slow_operation;
use super::now_ms;
use crate::db::log_database::{SlowOperation, TimingTotals};

const SUBJECT_BYTES: usize = 100;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Operation {
    ProgramStart,
    Turn,
    HarnessStart,
    HarnessPrompt,
    ToolCall,
    ContextAssembly,
    SessionWrite,
    DrawScreen,
    HttpRequest,
}

impl Operation {
    pub(super) const ALL: [Self; 9] = [
        Self::ProgramStart,
        Self::Turn,
        Self::HarnessStart,
        Self::HarnessPrompt,
        Self::ToolCall,
        Self::ContextAssembly,
        Self::SessionWrite,
        Self::DrawScreen,
        Self::HttpRequest,
    ];

    pub(super) const fn name(self) -> &'static str {
        match self {
            Self::ProgramStart => "program_start",
            Self::Turn => "turn",
            Self::HarnessStart => "harness_start",
            Self::HarnessPrompt => "harness_prompt",
            Self::ToolCall => "tool_call",
            Self::ContextAssembly => "context_assembly",
            Self::SessionWrite => "session_write",
            Self::DrawScreen => "draw_screen",
            Self::HttpRequest => "http_request",
        }
    }

    const fn slow_after(self) -> Duration {
        match self {
            Self::ProgramStart => Duration::from_secs(5),
            Self::Turn | Self::HarnessPrompt => Duration::from_secs(30 * 60),
            Self::HarnessStart => Duration::from_secs(20),
            Self::ToolCall => Duration::from_secs(5 * 60),
            Self::ContextAssembly | Self::HttpRequest => Duration::from_secs(2),
            Self::SessionWrite => Duration::from_millis(500),
            Self::DrawScreen => Duration::from_millis(250),
        }
    }
}

struct Counters {
    times: AtomicU64,
    failures: AtomicU64,
    total_us: AtomicU64,
    longest_us: AtomicU64,
}

impl Counters {
    const fn new() -> Self {
        Self {
            times: AtomicU64::new(0),
            failures: AtomicU64::new(0),
            total_us: AtomicU64::new(0),
            longest_us: AtomicU64::new(0),
        }
    }

    fn add(&self, took: Duration, failed: bool) {
        let took_us = u64::try_from(took.as_micros()).unwrap_or(u64::MAX);
        self.times.fetch_add(1, Ordering::Relaxed);
        self.failures
            .fetch_add(u64::from(failed), Ordering::Relaxed);
        self.total_us.fetch_add(took_us, Ordering::Relaxed);
        self.longest_us.fetch_max(took_us, Ordering::Relaxed);
    }

    fn take(&self) -> Option<TimingTotals> {
        let times = taken(&self.times);
        (times > 0).then(|| TimingTotals {
            times,
            failures: taken(&self.failures),
            total_us: taken(&self.total_us),
            longest_us: taken(&self.longest_us),
        })
    }
}

fn taken(counter: &AtomicU64) -> i64 {
    i64::try_from(counter.swap(0, Ordering::Relaxed)).unwrap_or(i64::MAX)
}

static COUNTERS: [Counters; Operation::ALL.len()] =
    [const { Counters::new() }; Operation::ALL.len()];

pub(super) fn take_totals() -> impl Iterator<Item = (Operation, TimingTotals)> {
    Operation::ALL
        .into_iter()
        .zip(&COUNTERS)
        .filter_map(|(operation, counters)| Some((operation, counters.take()?)))
}

#[must_use]
#[derive(Clone, Copy)]
pub struct Timing {
    operation: Operation,
    started: Instant,
}

#[derive(Clone, Copy, Default)]
pub struct Timed<'a> {
    pub failed: bool,
    pub subject: Option<&'a str>,
    pub session_id: Option<&'a str>,
}

impl Timed<'_> {
    pub fn ended<T, E>(result: &Result<T, E>) -> Self {
        Self {
            failed: result.is_err(),
            ..Self::default()
        }
    }
}

impl Timing {
    pub fn start(operation: Operation) -> Self {
        Self {
            operation,
            started: Instant::now(),
        }
    }

    pub fn end(self, timed: Timed<'_>) {
        let took = self.started.elapsed();
        if let Some(counters) = COUNTERS.get(self.operation as usize) {
            counters.add(took, timed.failed);
        }
        if took >= self.operation.slow_after() {
            self.record_as_slow(took, timed);
        }
    }

    fn record_as_slow(self, took: Duration, timed: Timed<'_>) {
        let duration_ms = i64::try_from(took.as_millis()).unwrap_or(i64::MAX);
        record_slow_operation(SlowOperation {
            operation: self.operation.name(),
            subject: timed
                .subject
                .and_then(|subject| subject.get(..subject.floor_char_boundary(SUBJECT_BYTES)))
                .map(super::redact_secrets),
            session_id: timed.session_id.map(str::to_owned),
            started_at_ms: now_ms().saturating_sub(duration_ms),
            duration_ms,
            failed: timed.failed,
        });
    }
}

static PROGRAM_START: OnceLock<Timing> = OnceLock::new();
static PROGRAM_IS_READY: AtomicBool = AtomicBool::new(false);

pub fn program_starts() {
    PROGRAM_START.get_or_init(|| Timing::start(Operation::ProgramStart));
}

pub fn program_is_ready() {
    if PROGRAM_IS_READY.swap(true, Ordering::Relaxed) {
        return;
    }
    if let Some(start) = PROGRAM_START.get() {
        start.end(Timed::default());
    }
}

pub(super) fn program_was_ready() -> bool {
    PROGRAM_IS_READY.load(Ordering::Relaxed)
}

pub(super) fn milliseconds_since_the_start() -> i64 {
    PROGRAM_START.get().map_or(0, |start| {
        i64::try_from(start.started.elapsed().as_millis()).unwrap_or(0)
    })
}
