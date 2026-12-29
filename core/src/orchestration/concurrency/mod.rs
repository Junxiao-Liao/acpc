mod clock;
mod health;
mod queue;
mod signs_of_life;
mod slots;

pub(crate) use clock::{WorkClock, seconds_from_environment};
pub(crate) use health::Rest;
pub(crate) use signs_of_life::{SignsOfLife, Silence, SilenceLimits};
pub(crate) use slots::{AgentSlots, Availability, QueuedTurn, SlotTicket};

use crate::registry::ConcurrencyLimit;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct CountedAgent {
    pub harness_id: String,
    pub model_id: Option<String>,
}

impl CountedAgent {
    fn counts_towards(&self, limit: &ConcurrencyLimit) -> bool {
        self.harness_id == limit.harness_id
            && (limit.model_id.is_none() || limit.model_id == self.model_id)
    }
}
