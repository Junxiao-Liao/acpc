use rust_i18n::t;
use tokio::task::JoinSet;

use super::{Arc, Duration, OnceLock, WorkingTurn, publish_notice};
use crate::orchestration::concurrency::seconds_from_environment;
use crate::orchestration::strings::{WORKER_SILENT_MINUTES, WORKER_SILENT_SECONDS};
use crate::turn_queue::CancellationOrigin;

const SILENCE_SECS_ENV: &str = "ACPC_WORKER_SILENCE_SECS";
const SILENCE_LIMIT: Duration = Duration::from_mins(10);

pub(super) struct TimeLimits {
    pub(super) hit: Arc<OnceLock<String>>,
    turn: Arc<WorkingTurn>,
    watches: JoinSet<()>,
}

impl TimeLimits {
    pub(super) fn new(turn: Arc<WorkingTurn>) -> Self {
        Self {
            hit: Arc::new(OnceLock::new()),
            turn,
            watches: JoinSet::new(),
        }
    }

    pub(super) fn end_assignment_after_silence(&mut self) {
        let limit = seconds_from_environment(SILENCE_SECS_ENV).unwrap_or(SILENCE_LIMIT);
        let seconds = limit.as_secs();
        let report = if seconds.is_multiple_of(60) {
            t!(WORKER_SILENT_MINUTES, count = seconds / 60)
        } else {
            t!(WORKER_SILENT_SECONDS, count = seconds)
        };
        let turn = Arc::clone(&self.turn);
        self.end_assignment_after(
            async move { turn.no_sign_of_life_for(limit).await },
            report.into_owned(),
        );
    }

    pub(super) fn end_assignment_after(
        &mut self,
        time_used_up: impl Future<Output = ()> + Send + 'static,
        report: String,
    ) {
        let hit = Arc::clone(&self.hit);
        let turn = Arc::clone(&self.turn);
        self.watches.spawn(async move {
            tokio::select! {
                biased;
                _ = turn.cancellation.cancelled() => return,
                _ = time_used_up => {}
            }
            let _ = hit.set(report.clone());
            turn.cancellation
                .cancel(CancellationOrigin::TimeoutOrWatchdog);
            publish_notice(&turn.active, &turn.opening, "warning", &report).await;
            turn.shared.notify_changed();
        });
    }
}
