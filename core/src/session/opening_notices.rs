use acpc_protocol::events::Event;
use uuid::Uuid;

use super::Session;
use crate::local_events::LocalEventStore;
use crate::session_notice::session_notice;

#[derive(Default)]
pub(crate) struct OpeningNotices {
    texts: Vec<String>,
    recorded: usize,
}

impl Session {
    pub(crate) fn with_notice(mut self, text: Option<String>) -> Self {
        text.into_iter().for_each(|text| self.add_notice(text));
        self
    }

    pub(crate) fn add_notice(&mut self, text: String) {
        if !self.opening_notices.texts.contains(&text) {
            self.opening_notices.texts.push(text);
        }
    }

    pub fn opening_notices(&self) -> &[String] {
        &self.opening_notices.texts
    }

    pub fn take_notice_events(&mut self) -> Vec<Event> {
        let notices = &mut self.opening_notices;
        let events = notices
            .texts
            .iter()
            .skip(notices.recorded)
            .map(|text| Event::AgentUpdate {
                update: session_notice(text),
            })
            .collect();
        notices.recorded = notices.texts.len();
        events
    }

    pub async fn record_notices(
        &mut self,
        store: &LocalEventStore,
        logical_session_id: Uuid,
    ) -> anyhow::Result<()> {
        let events = self.take_notice_events();
        if events.is_empty() {
            return Ok(());
        }
        store.append_batch(logical_session_id, events).await?;
        Ok(())
    }
}
