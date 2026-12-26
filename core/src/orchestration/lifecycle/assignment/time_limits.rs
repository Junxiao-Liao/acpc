use tokio::task::JoinSet;

use super::{Arc, OnceLock, WorkingTurn, publish_notice};
use crate::turn_queue::CancellationOrigin;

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
