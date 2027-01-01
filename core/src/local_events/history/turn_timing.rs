use std::collections::HashMap;

use acpc_protocol::events::{Event, SessionEvent};
use uuid::Uuid;

use crate::diagnostics::{Operation, Timed, Timing};

#[derive(Default)]
pub(super) struct TurnTiming {
    running: HashMap<Uuid, Timing>,
}

impl TurnTiming {
    pub(super) fn follow(&mut self, saved: &[SessionEvent]) {
        for event in saved {
            match event.event {
                Event::PromptSubmitted { steered: false, .. } => {
                    self.running
                        .insert(event.logical_session_id, Timing::start(Operation::Turn));
                }
                Event::PromptFinished { .. } | Event::PromptCancelled { .. } => {
                    self.end(event.logical_session_id, false);
                }
                Event::PromptFailed { .. } => self.end(event.logical_session_id, true),
                _ => {}
            }
        }
    }

    fn end(&mut self, logical_session_id: Uuid, failed: bool) {
        if let Some(timing) = self.running.remove(&logical_session_id) {
            timing.end(Timed {
                failed,
                subject: None,
                session_id: Some(&logical_session_id.to_string()),
            });
        }
    }
}
