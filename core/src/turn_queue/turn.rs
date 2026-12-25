use acpc_protocol::events::Event;
use acpc_protocol::orchestration::ResearchRequest;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

#[derive(Clone)]
pub struct QueuedTurn {
    pub id: Uuid,
    pub text: String,
    pub research: Option<ResearchRequest>,
    pub cancellation: CancellationToken,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TurnOutcome {
    Finished,
    Cancelled,
    Failed,
}

impl TurnOutcome {
    pub fn event(self, turn_id: Uuid, reason: Option<String>) -> Event {
        match self {
            Self::Finished => Event::PromptFinished {
                turn_id: Some(turn_id),
            },
            Self::Cancelled => Event::PromptCancelled { turn_id },
            Self::Failed => Event::PromptFailed {
                turn_id: Some(turn_id),
                reason,
            },
        }
    }
}
