use tokio::sync::mpsc::{Receiver, Sender};
use tokio_util::sync::CancellationToken;

use super::{OrchestrationUpdate, ProjectionMessage, UsageRollup, expand_message};

const PROJECTION_CHANNEL_CAPACITY: usize = 4096;

pub(crate) fn projection_channel() -> (Sender<ProjectionMessage>, Receiver<ProjectionMessage>) {
    tokio::sync::mpsc::channel(PROJECTION_CHANNEL_CAPACITY)
}

pub(crate) struct TurnUpdates<'a> {
    receiver: Receiver<ProjectionMessage>,
    usage: &'a mut UsageRollup,
    turn_over: CancellationToken,
}

impl<'a> TurnUpdates<'a> {
    pub(crate) fn new(receiver: Receiver<ProjectionMessage>, usage: &'a mut UsageRollup) -> Self {
        Self {
            receiver,
            usage,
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
        Some(expand_message(message, self.usage))
    }
}
