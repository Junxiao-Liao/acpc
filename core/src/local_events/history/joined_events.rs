use std::collections::HashMap;

use acpc_protocol::events::{Event, SessionEvent};

use super::merge_updates::{comes_from_worker, is_stream, merge_later, sender_of};

#[derive(Default)]
pub(super) struct JoinedEvents {
    events: Vec<SessionEvent>,
    latest_of_worker: HashMap<String, usize>,
}

impl JoinedEvents {
    pub(super) fn add(&mut self, event: SessionEvent) {
        let lead = event.logical_session_id.to_string();
        if !comes_from_worker(&event.event, &lead) {
            if !matches!(event.event, Event::AgentUpdate { .. }) {
                self.latest_of_worker.clear();
            }
            self.events.push(event);
            return;
        }
        let Some(worker) = sender_of(&event.event) else {
            self.events.push(event);
            return;
        };
        let before = self
            .latest_of_worker
            .get(worker)
            .and_then(|index| self.events.get_mut(*index));
        if before.is_some_and(|before| merge_later(&mut before.event, &event.event)) {
            return;
        }
        if is_stream(&event.event) {
            self.latest_of_worker
                .insert(worker.to_owned(), self.events.len());
        } else {
            self.latest_of_worker.clear();
        }
        self.events.push(event);
    }

    pub(super) fn into_events(self) -> Vec<SessionEvent> {
        self.events
    }
}
