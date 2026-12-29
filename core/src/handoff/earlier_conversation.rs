use uuid::Uuid;

use crate::local_events::LocalEventStore;
use crate::local_events::conversation_text::{conversation_text, room_beside};
use crate::prompts;

pub(super) async fn room_beside_prompt(
    store: &LocalEventStore,
    session: Uuid,
    up_to_seq: i64,
    other_bytes: usize,
) -> anyhow::Result<usize> {
    let window = store.latest_context_window(session, up_to_seq).await?;
    let around = prompts::EARLIER_CONVERSATION.len() + prompts::FIRST_PROMPT.len();
    Ok(room_beside(window, other_bytes + around))
}

pub(super) async fn conversation_beside(
    store: &LocalEventStore,
    session: Uuid,
    up_to_seq: i64,
    other_bytes: usize,
) -> anyhow::Result<String> {
    let room = room_beside_prompt(store, session, up_to_seq, other_bytes).await?;
    conversation_text(store, session, up_to_seq, room).await
}

pub(super) fn with_earlier_conversation(
    conversation: &str,
    message: &str,
) -> anyhow::Result<String> {
    if conversation.is_empty() {
        return Ok(message.to_owned());
    }
    prompts::render(
        "handoff/earlier_conversation.md",
        prompts::EARLIER_CONVERSATION,
        &[("conversation", conversation), ("message", message)],
    )
}
