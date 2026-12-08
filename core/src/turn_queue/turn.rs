use tokio_util::sync::CancellationToken;
use uuid::Uuid;

#[derive(Clone)]
pub struct QueuedTurn {
    pub id: Uuid,
    pub text: String,
    pub cancellation: CancellationToken,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TurnOutcome {
    Finished,
    Cancelled,
    Failed,
}
