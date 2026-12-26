use std::sync::atomic::AtomicUsize;

use acpc_protocol::orchestration::AssignmentLifecycle;
use tokio_util::sync::CancellationToken;

use super::{
    ActiveContext, Arc, ControlShared, Duration, OpeningProjection, Ordering, publish_state,
};
use crate::orchestration::concurrency::{QueuedTurn, SignsOfLife, SlotTicket, WorkClock};
use crate::orchestration::projection::queued_state;

pub(crate) struct WorkingTurn {
    pub shared: Arc<ControlShared>,
    pub active: ActiveContext,
    pub opening: OpeningProjection,
    pub ticket: SlotTicket,
    pub cancellation: CancellationToken,
    pub clock: WorkClock,
    pub open_decisions: AtomicUsize,
    pub signs_of_life: SignsOfLife,
}

impl WorkingTurn {
    pub(crate) async fn wait_to_start(&self, queued: QueuedTurn) {
        self.wait_in_queue(queued).await;
        self.set_state(AssignmentLifecycle::Starting).await;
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
        let waits_for_others =
            || self.open_decisions.load(Ordering::SeqCst) > 0 || self.clock.is_paused();
        self.signs_of_life
            .missing_for(limit, waits_for_others)
            .await;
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
