use std::sync::Arc;

use acpc_protocol::events::{Event, SessionEvent};
use anyhow::anyhow;
use uuid::Uuid;

use super::database::{
    EncodedEvent, LocalEventStore, append_events, immediate_transaction, numbered_events,
};
use crate::research::research_command_line;

const PROMPT_EVENTS: &str = "SELECT payload FROM session_events WHERE logical_session_id = ?1 AND kind IN ('prompt_queued','prompt_submitted','prompt_cancelled','prompt_finished','queued_prompt_discarded') ORDER BY seq ASC";

type WaitingPrompt = (Uuid, String);

impl LocalEventStore {
    pub async fn take_waiting_prompts(
        &self,
        logical_session_id: Uuid,
    ) -> anyhow::Result<Vec<String>> {
        let (texts, discarded) = self
            .write_exclusively(move |db| discard_waiting_prompts(db, logical_session_id))
            .await?;
        self.announce(logical_session_id, &discarded);
        Ok(texts)
    }
}

async fn discard_waiting_prompts(
    mut db: toasty::Db,
    logical_session_id: Uuid,
) -> anyhow::Result<(Vec<String>, Arc<[SessionEvent]>)> {
    let key = logical_session_id.to_string();
    let mut transaction = immediate_transaction(&mut db).await?;
    let rows = toasty::sql::query(PROMPT_EVENTS)
        .bind(key.as_str())
        .exec(&mut transaction)
        .await?;
    let mut waiting = Vec::new();
    for row in &rows {
        let payload = row
            .as_record()
            .and_then(|record| record.fields.first())
            .and_then(crate::db::value_as_string)
            .ok_or_else(|| anyhow!("prompt event payload is not text"))?;
        follow_prompt(&mut waiting, serde_json::from_str(&payload)?);
    }
    let (ids, texts): (Vec<_>, Vec<_>) = waiting.into_iter().unzip();
    if ids.is_empty() {
        return Ok((texts, Arc::default()));
    }
    let events = ids
        .into_iter()
        .map(|turn_id| EncodedEvent::new(Event::QueuedPromptDiscarded { turn_id }))
        .collect::<anyhow::Result<Vec<_>>>()?;
    let first_seq = append_events(&mut transaction, &key, &events).await?;
    transaction.commit().await?;
    Ok((
        texts,
        numbered_events(logical_session_id, first_seq, events),
    ))
}

fn follow_prompt(waiting: &mut Vec<WaitingPrompt>, event: Event) {
    let settled = match event {
        Event::PromptQueued {
            turn_id,
            text,
            research,
        } => {
            let typed = match &research {
                Some(request) => research_command_line(request, &text),
                None => text,
            };
            waiting.push((turn_id, typed));
            return;
        }
        Event::PromptSubmitted {
            turn_id,
            source_turn_id,
            ..
        } => [turn_id, source_turn_id],
        Event::PromptCancelled { turn_id } | Event::QueuedPromptDiscarded { turn_id } => {
            [Some(turn_id), None]
        }
        Event::PromptFinished { turn_id: None } => {
            waiting.clear();
            return;
        }
        _ => return,
    };
    waiting.retain(|(id, _)| !settled.contains(&Some(*id)));
}
