use rust_i18n::t;
use tokio::task::JoinSet;

use super::{Arc, Duration, OnceLock, WorkingTurn, publish_notice};
use crate::orchestration::concurrency::{Silence, SilenceLimits, seconds_from_environment};
use crate::orchestration::strings::{
    WORKER_SILENT_MINUTES, WORKER_SILENT_SECONDS, WORKER_SILENT_WHILE_RUNNING,
};
use crate::turn_queue::CancellationOrigin;

const SILENCE_SECS_ENV: &str = "ACPC_WORKER_SILENCE_SECS";
const SILENCE_LIMITS: SilenceLimits = SilenceLimits {
    without_open_tool: Duration::from_mins(10),
    with_open_tool: Duration::from_mins(30),
};

pub(super) struct TimeLimits {
    hit: Arc<OnceLock<String>>,
    turn: Arc<WorkingTurn>,
    watches: JoinSet<()>,
}

impl TimeLimits {
    pub(super) fn new(turn: Arc<WorkingTurn>, hit: Arc<OnceLock<String>>) -> Self {
        Self {
            hit,
            turn,
            watches: JoinSet::new(),
        }
    }

    pub(super) fn end_assignment_after_silence(&mut self) {
        let limits = seconds_from_environment(SILENCE_SECS_ENV).map_or(SILENCE_LIMITS, |seconds| {
            SilenceLimits {
                without_open_tool: seconds,
                with_open_tool: seconds,
            }
        });
        let turn = Arc::clone(&self.turn);
        self.end_assignment_when(async move {
            report_of_silence(&turn.no_sign_of_life_for(limits).await)
        });
    }

    pub(super) fn end_assignment_after(
        &mut self,
        time_used_up: impl Future<Output = ()> + Send + 'static,
        report: String,
    ) {
        self.end_assignment_when(async move {
            time_used_up.await;
            report
        });
    }

    fn end_assignment_when(&mut self, limit_hit: impl Future<Output = String> + Send + 'static) {
        let hit = Arc::clone(&self.hit);
        let turn = Arc::clone(&self.turn);
        self.watches.spawn(async move {
            let report = tokio::select! {
                biased;
                _ = turn.cancellation.cancelled() => return,
                report = limit_hit => report,
            };
            let _ = hit.set(report.clone());
            turn.cancellation
                .cancel(CancellationOrigin::TimeoutOrWatchdog);
            publish_notice(&turn.active, &turn.opening, "warning", &report).await;
            turn.shared.notify_changed();
        });
    }
}

fn report_of_silence(silence: &Silence) -> String {
    let seconds = silence.limit.as_secs();
    let duration = if seconds.is_multiple_of(60) {
        t!(WORKER_SILENT_MINUTES, count = seconds / 60)
    } else {
        t!(WORKER_SILENT_SECONDS, count = seconds)
    };
    match silence.open_tool.as_deref() {
        Some(tool) if !tool.is_empty() => {
            t!(WORKER_SILENT_WHILE_RUNNING, silence = duration, tool = tool).into_owned()
        }
        _ => duration.into_owned(),
    }
}
