use acpc_protocol::events::Event;
use acpc_protocol::orchestration::ResearchRequest;
use uuid::Uuid;

use super::{LocalEventStore, orm};

pub(crate) struct PromptOfConversation {
    pub seq: i64,
    pub turn_id: Option<Uuid>,
    pub text: String,
    pub steered: bool,
    pub research: Option<ResearchRequest>,
}

impl LocalEventStore {
    pub(crate) async fn prompts_of_conversation(
        &self,
        logical_session_id: Uuid,
    ) -> anyhow::Result<Vec<PromptOfConversation>> {
        let rows = self
            .events_of_kind(logical_session_id, "prompt_submitted")
            .await?;
        Ok(rows
            .into_iter()
            .filter_map(|(seq, event)| match event {
                Event::PromptSubmitted {
                    text,
                    turn_id,
                    steered,
                    research,
                    ..
                } => Some(PromptOfConversation {
                    seq,
                    turn_id,
                    text,
                    steered,
                    research,
                }),
                _ => None,
            })
            .collect())
    }

    pub(crate) async fn first_harness_bound(
        &self,
        logical_session_id: Uuid,
    ) -> anyhow::Result<Option<i64>> {
        let rows = self
            .events_of_kind(logical_session_id, "harness_bound")
            .await?;
        Ok(rows.first().map(|(seq, _)| *seq))
    }

    async fn events_of_kind(
        &self,
        logical_session_id: Uuid,
        kind: &str,
    ) -> anyhow::Result<Vec<(i64, Event)>> {
        let mut db = self.db();
        let rows = orm::SessionEventRow::filter(
            orm::SessionEventRow::fields()
                .logical_session_id()
                .eq(logical_session_id.to_string())
                .and(orm::SessionEventRow::fields().kind().eq(kind.to_owned())),
        )
        .order_by(orm::SessionEventRow::fields().seq().asc())
        .exec(&mut db)
        .await?;
        Ok(rows
            .into_iter()
            .filter_map(|row| {
                let event = serde_json::from_str(&row.payload).ok()?;
                Some((row.seq, event))
            })
            .collect())
    }
}
