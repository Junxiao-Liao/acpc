use super::attempts::{Attempts, SlotPlace};
use super::{ActiveContext, Arc, AssignmentLaunch, AssignmentSpec, ControlShared};
use crate::orchestration::concurrency::{QueuedTurn, SlotTicket};
use crate::turn_queue::Cancellation;

pub(crate) struct AssignmentStart {
    pub spec: AssignmentSpec,
    pub launch: AssignmentLaunch,
    pub cancellation: Cancellation,
    pub ticket: SlotTicket,
    pub queued: Option<QueuedTurn>,
}

pub(crate) fn spawn_assignment(
    shared: Arc<ControlShared>,
    active: ActiveContext,
    start: AssignmentStart,
) {
    let AssignmentStart {
        spec,
        launch,
        cancellation,
        ticket,
        queued,
    } = start;
    let attempts = Attempts::new(shared, active, spec, launch, cancellation);
    tokio::spawn(Box::pin(attempts.run(SlotPlace { ticket, queued })));
}
