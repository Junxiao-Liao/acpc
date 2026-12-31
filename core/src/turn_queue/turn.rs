use acpc_protocol::events::Event;
use acpc_protocol::orchestration::ResearchRequest;
use uuid::Uuid;

use super::Cancellation;
use crate::orchestration::boards::is_swarm_command;

#[derive(Clone)]
pub struct QueuedTurn {
    pub id: Uuid,
    pub text: String,
    pub research: Option<ResearchRequest>,
    pub cancellation: Cancellation,
}

impl QueuedTurn {
    pub(super) fn may_join_running_turn(&self) -> bool {
        self.research.is_none() && !is_swarm_command(&self.text)
    }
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
