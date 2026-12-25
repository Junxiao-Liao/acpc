use acpc_protocol::events::{Event, SessionEvent};
use uuid::Uuid;

use super::{WorkEntry, apply_summary_control_event, now_ms, sanitize_title};

impl WorkEntry {
    pub(super) fn follow(&mut self, id: Uuid, event: &SessionEvent) -> bool {
        self.summary.last_activity_ms = now_ms();
        let turn_changed = self.follow_turn(&event.event);
        apply_summary_control_event(&mut self.summary, id, event) || turn_changed
    }

    fn follow_turn(&mut self, event: &Event) -> bool {
        match event {
            Event::PromptSubmitted {
                text,
                steered: false,
                ..
            } => {
                self.summary.working = true;
                if std::mem::take(&mut self.unnamed) {
                    let first_line = text.trim().lines().next().unwrap_or_default();
                    self.summary.title = sanitize_title(first_line, &self.summary.title);
                }
                true
            }
            Event::PromptFinished { .. }
            | Event::PromptFailed { .. }
            | Event::PromptCancelled { .. } => {
                self.summary.working = false;
                true
            }
            _ => false,
        }
    }
}
