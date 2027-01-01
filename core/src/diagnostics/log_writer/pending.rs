use std::collections::BTreeMap;

use crate::db::log_database::{ErrorRecord, HourlyTiming, SlowOperation, TimingTotals};
use crate::diagnostics::timings::{Operation, take_totals};

const MOST_ERRORS: usize = 200;
const MOST_SLOW_OPERATIONS: usize = 200;
const MOST_HOURLY_TIMINGS: usize = 48 * Operation::ALL.len();
const HOUR_MS: i64 = 60 * 60 * 1000;

#[derive(Default)]
pub(super) struct PendingRecords {
    errors: Vec<ErrorRecord>,
    slow_operations: Vec<SlowOperation>,
    timings: BTreeMap<(i64, Operation), TimingTotals>,
    dropped: i64,
}

impl PendingRecords {
    pub(super) fn add_error(&mut self, error: ErrorRecord) {
        if let Some(known) = self
            .errors
            .iter_mut()
            .rev()
            .find(|known| known.is_the_same_as(&error))
        {
            known.times = known.times.saturating_add(error.times);
            known.last_at_ms = error.last_at_ms;
        } else if self.errors.len() < MOST_ERRORS {
            self.errors.push(error);
        } else {
            self.dropped += 1;
        }
    }

    pub(super) fn add_slow_operation(&mut self, operation: SlowOperation) {
        if self.slow_operations.len() < MOST_SLOW_OPERATIONS {
            self.slow_operations.push(operation);
        } else {
            self.dropped += 1;
        }
    }

    pub(super) fn take_timings(&mut self, now_ms: i64) {
        let hour_start_ms = now_ms - now_ms.rem_euclid(HOUR_MS);
        for (operation, totals) in take_totals() {
            let known = self.timings.entry((hour_start_ms, operation)).or_default();
            *known = known.with(totals);
        }
        while self.timings.len() > MOST_HOURLY_TIMINGS {
            self.timings.pop_first();
            self.dropped += 1;
        }
    }

    pub(super) fn is_empty(&self) -> bool {
        self.errors.is_empty() && self.slow_operations.is_empty() && self.timings.is_empty()
    }

    pub(super) fn clear(&mut self) {
        self.errors.clear();
        self.slow_operations.clear();
        self.timings.clear();
    }

    pub(super) fn errors(&self) -> &[ErrorRecord] {
        &self.errors
    }

    pub(super) fn slow_operations(&self) -> &[SlowOperation] {
        &self.slow_operations
    }

    pub(super) fn hourly_timings(&self) -> Vec<HourlyTiming> {
        self.timings
            .iter()
            .map(|((hour_start_ms, operation), totals)| HourlyTiming {
                hour_start_ms: *hour_start_ms,
                operation: operation.name(),
                totals: *totals,
            })
            .collect()
    }

    pub(super) const fn dropped(&self) -> i64 {
        self.dropped
    }
}
