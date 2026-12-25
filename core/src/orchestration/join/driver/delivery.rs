use tokio::sync::mpsc::{Receiver, Sender};
use tokio_util::sync::CancellationToken;

use super::dispatch::{capped_updates, essential_update};
use super::{MAX_TURN_EVENTS, OrchestrationUpdate, ProjectionMessage, UsageRollup};

const MAX_ESSENTIAL_OVERFLOW_EVENTS: usize = 512;
const PROJECTION_CHANNEL_CAPACITY: usize = 4096;

#[derive(Default)]
pub(super) struct ProjectionBudget {
    count: usize,
    essential_overflow: usize,
    pub(super) truncation_notice_sent: bool,
}

impl ProjectionBudget {
    pub(super) fn admit(&mut self, update: &OrchestrationUpdate) -> bool {
        if self.count < MAX_TURN_EVENTS {
            self.count += 1;
            return true;
        }
        if essential_update(&update.update)
            && self.essential_overflow < MAX_ESSENTIAL_OVERFLOW_EVENTS
        {
            self.essential_overflow += 1;
            return true;
        }
        false
    }
}

pub(crate) fn projection_channel() -> (Sender<ProjectionMessage>, Receiver<ProjectionMessage>) {
    tokio::sync::mpsc::channel(PROJECTION_CHANNEL_CAPACITY)
}

pub(crate) struct TurnUpdates<'a> {
    receiver: Receiver<ProjectionMessage>,
    usage: &'a mut UsageRollup,
    budget: ProjectionBudget,
    turn_over: CancellationToken,
}

impl<'a> TurnUpdates<'a> {
    pub(crate) fn new(receiver: Receiver<ProjectionMessage>, usage: &'a mut UsageRollup) -> Self {
        Self {
            receiver,
            usage,
            budget: ProjectionBudget::default(),
            turn_over: CancellationToken::new(),
        }
    }

    pub(crate) fn until_the_end_of<Turn: Future>(
        &self,
        turn: Turn,
    ) -> impl Future<Output = Turn::Output> + use<Turn> {
        let turn_over = self.turn_over.clone();
        async move {
            let result = turn.await;
            turn_over.cancel();
            result
        }
    }

    pub(crate) async fn next(&mut self) -> Option<Vec<OrchestrationUpdate>> {
        let message = tokio::select! {
            biased;
            message = self.receiver.recv() => message,
            _ = self.turn_over.cancelled() => self.receiver.try_recv().ok(),
        }?;
        Some(capped_updates(message, self.usage, &mut self.budget))
    }
}
