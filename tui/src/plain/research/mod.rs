mod display;
mod oneshot;
mod queued_turn;

pub(super) use oneshot::run_oneshot_research;
pub(super) use queued_turn::{QueuedResearch, queue_research};
