use std::sync::atomic::AtomicUsize;

use acpc_protocol::orchestration::AssignmentLifecycle;
use rust_i18n::t;

use super::{
    ActiveContext, Arc, ControlShared, DriverError, Duration, OpeningProjection, Ordering,
    first_line, publish_notice, publish_state, rate_limit_cooldown,
};
use crate::driver_error::classify_stop_or_notice;
use crate::orchestration::concurrency::{
    CountedAgent, QueuedTurn, SignsOfLife, SlotTicket, WorkClock, seconds_from_environment,
};
use crate::orchestration::projection::{cooling_state, queued_state};
use crate::orchestration::strings::WORKER_WAITS_FOR_CANDIDATE;
use crate::session::failure_notice;
use crate::turn_queue::Cancellation;

const CONTEXT_STALL_SECS_ENV: &str = "ACPC_CONTEXT_STALL_SECS";
const CONTEXT_STALL_LIMIT: Duration = Duration::from_mins(2);
const TIME_BETWEEN_LOOKS_AT_COOLDOWN: Duration = Duration::from_secs(2);

pub(crate) struct WorkingTurn {
    pub shared: Arc<ControlShared>,
    pub active: ActiveContext,
    pub opening: OpeningProjection,
    pub ticket: SlotTicket,
    pub cancellation: Cancellation,
    pub clock: WorkClock,
    pub open_decisions: AtomicUsize,
    pub signs_of_life: SignsOfLife,
}

impl WorkingTurn {
    pub(crate) async fn wait_to_start(&self, queued: QueuedTurn) {
        self.wait_in_queue(queued).await;
        self.set_state(AssignmentLifecycle::Starting).await;
    }

    pub(crate) async fn wait_for_candidate(&self, agent: &CountedAgent) -> bool {
        let slots = &self.active.config.slots;
        let mut waited = false;
        while !self.cancellation.is_cancelled() {
            let availability = slots.availability_of(agent.clone()).await;
            let Some(cooling_down) = availability
                .cooling_down
                .filter(|cooling_down| cooling_down.passes_by_itself)
            else {
                break;
            };
            if !waited {
                self.ticket.pause();
                self.clock.set_paused(true);
                self.set_state(AssignmentLifecycle::Queued).await;
                publish_state(&self.active, &self.opening, cooling_state(&cooling_down)).await;
                let notice = t!(
                    WORKER_WAITS_FOR_CANDIDATE,
                    seconds = cooling_down.seconds_left(),
                    reason = cooling_down.reason
                );
                publish_notice(&self.active, &self.opening, "info", &notice).await;
                waited = true;
            }
            tokio::select! {
                _ = self.cancellation.cancelled() => {}
                _ = tokio::time::sleep(cooling_down.left.min(TIME_BETWEEN_LOOKS_AT_COOLDOWN)) => {}
            }
        }
        if waited {
            self.resume().await;
            self.signs_of_life.show();
        }
        waited
    }

    pub(crate) fn follow_rate_limit(&self, update: &serde_json::Value) {
        if let Some(notice) = failure_notice(update)
            && let DriverError::RateLimited { retry_after, .. } =
                classify_stop_or_notice(None, &notice)
        {
            self.ticket
                .report_rate_limit_pause(rate_limit_cooldown(retry_after), first_line(&notice));
        }
    }

    pub(crate) async fn resume(&self) {
        if let Some(queued) = self.ticket.resume().await {
            publish_state(&self.active, &self.opening, queued_state(&queued.limit)).await;
            self.set_state(AssignmentLifecycle::Queued).await;
            self.wait_in_queue(queued).await;
            self.set_state(AssignmentLifecycle::Running).await;
            publish_state(
                &self.active,
                &self.opening,
                serde_json::json!({"state":"running"}),
            )
            .await;
        }
        self.clock.set_paused(false);
    }

    pub(crate) fn wait_for_children(&self, all_queued: bool) {
        self.ticket.pause();
        self.clock.set_paused(all_queued);
    }

    pub(crate) fn wait_for_decision(self: &Arc<Self>) -> DecisionWait {
        self.open_decisions.fetch_add(1, Ordering::SeqCst);
        self.ticket.pause();
        self.clock.set_paused(true);
        DecisionWait {
            turn: Arc::clone(self),
        }
    }

    pub(crate) async fn no_sign_of_life_for(&self, limit: Duration) {
        self.signs_of_life
            .missing_for(limit, || self.waits_for_others())
            .await;
    }

    pub(crate) async fn stalled_with_full_context(&self) {
        let limit = seconds_from_environment(CONTEXT_STALL_SECS_ENV).unwrap_or(CONTEXT_STALL_LIMIT);
        self.signs_of_life
            .missing_with_full_context(limit, || self.waits_for_others())
            .await;
    }

    fn waits_for_others(&self) -> bool {
        self.open_decisions.load(Ordering::SeqCst) > 0 || self.clock.is_paused()
    }

    pub(crate) fn finish(&self) {
        self.ticket.leave();
    }

    async fn wait_in_queue(&self, queued: QueuedTurn) {
        self.clock.set_paused(true);
        tokio::select! {
            _ = self.cancellation.cancelled() => {}
            _ = queued.ready() => {}
        }
        self.clock.set_paused(false);
        self.signs_of_life.show();
    }

    async fn set_state(&self, state: AssignmentLifecycle) {
        self.shared
            .set_assignment_state(&self.opening.projection_id, state)
            .await;
    }
}

pub(crate) struct DecisionWait {
    turn: Arc<WorkingTurn>,
}

impl DecisionWait {
    pub(crate) async fn over(self) {
        let turn = Arc::clone(&self.turn);
        drop(self);
        if turn.open_decisions.load(Ordering::SeqCst) == 0 {
            turn.resume().await;
        }
    }
}

impl Drop for DecisionWait {
    fn drop(&mut self) {
        self.turn.open_decisions.fetch_sub(1, Ordering::SeqCst);
        self.turn.signs_of_life.show();
    }
}
