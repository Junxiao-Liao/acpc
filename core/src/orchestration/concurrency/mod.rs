mod clock;
mod queue;
mod signs_of_life;
mod slots;

pub(crate) use clock::WorkClock;
pub(crate) use signs_of_life::SignsOfLife;
pub(crate) use slots::{AgentSlots, QueuedTurn, SlotTicket};

use crate::registry::ConcurrencyLimit;

#[derive(Clone, Debug, PartialEq, Eq)]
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
