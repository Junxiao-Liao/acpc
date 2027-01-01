pub(crate) struct ProgramRun {
    pub(crate) id: String,
    pub(crate) program: &'static str,
    pub(crate) version: &'static str,
    pub(crate) platform: String,
    pub(crate) process_id: i64,
    pub(crate) started_at_ms: i64,
}

pub(crate) struct ErrorRecord {
    pub(crate) component: String,
    pub(crate) event: String,
    pub(crate) message: String,
    pub(crate) session_id: Option<String>,
    pub(crate) details: Option<String>,
    pub(crate) first_at_ms: i64,
    pub(crate) last_at_ms: i64,
    pub(crate) times: i64,
}

impl ErrorRecord {
    pub(crate) fn is_the_same_as(&self, other: &Self) -> bool {
        self.message == other.message
            && self.event == other.event
            && self.component == other.component
            && self.session_id == other.session_id
    }
}

#[derive(Clone, Copy, Default)]
pub(crate) struct TimingTotals {
    pub(crate) times: i64,
    pub(crate) failures: i64,
    pub(crate) total_us: i64,
    pub(crate) longest_us: i64,
}

impl TimingTotals {
    pub(crate) fn with(self, other: Self) -> Self {
        Self {
            times: self.times.saturating_add(other.times),
            failures: self.failures.saturating_add(other.failures),
            total_us: self.total_us.saturating_add(other.total_us),
            longest_us: self.longest_us.max(other.longest_us),
        }
    }
}

pub(crate) struct HourlyTiming {
    pub(crate) hour_start_ms: i64,
    pub(crate) operation: &'static str,
    pub(crate) totals: TimingTotals,
}

pub(crate) struct SlowOperation {
    pub(crate) operation: &'static str,
    pub(crate) subject: Option<String>,
    pub(crate) session_id: Option<String>,
    pub(crate) started_at_ms: i64,
    pub(crate) duration_ms: i64,
    pub(crate) failed: bool,
}

pub(crate) struct CpuProfile {
    pub(crate) started_at_ms: i64,
    pub(crate) duration_ms: i64,
    pub(crate) samples_per_second: i64,
    pub(crate) samples: i64,
    pub(crate) stacks: String,
}

pub(crate) struct LogRecords<'a> {
    pub(crate) run: &'a ProgramRun,
    pub(crate) now_ms: i64,
    pub(crate) ended_at_ms: Option<i64>,
    pub(crate) dropped_records: i64,
    pub(crate) errors: &'a [ErrorRecord],
    pub(crate) hourly_timings: &'a [HourlyTiming],
    pub(crate) slow_operations: &'a [SlowOperation],
    pub(crate) cpu_profile: Option<&'a CpuProfile>,
}
