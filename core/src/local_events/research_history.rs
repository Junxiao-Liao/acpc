use acpc_protocol::events::{Event, OwedContext};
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

    pub(crate) async fn binding_of_native_session(
        &self,
        logical_session_id: Uuid,
    ) -> anyhow::Result<Option<(i64, Option<OwedContext>)>> {
        let rows = self
            .events_of_kind(logical_session_id, "harness_bound")
            .await?;
        let mut bindings = rows
            .into_iter()
            .rev()
            .filter_map(|(seq, event)| match event {
                Event::HarnessBound {
                    native_session_id,
                    context_owed,
                    ..
                } => Some((native_session_id, seq, context_owed)),
                _ => None,
            });
        let Some((native_session_id, latest_seq, owed)) = bindings.next() else {
            return Ok(None);
        };
        if owed.is_some() {
            return Ok(Some((latest_seq, owed)));
        }
        let mut before_renames = bindings.take_while(|(id, ..)| *id == native_session_id);
        let owing = before_renames.find_map(|(_, seq, owed)| owed.map(|owed| (seq, Some(owed))));
        Ok(Some(owing.unwrap_or((latest_seq, None))))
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
