use std::path::Path;

use acpc_protocol::events::{Event, OwedContext};
use serde_json::Value;
use uuid::Uuid;

use super::compile::{compile_handoff, format_handoff};
use super::earlier_conversation::{
    conversation_beside, room_beside_prompt, with_earlier_conversation,
};
use crate::diagnostics::{Operation, Timed, Timing};
use crate::local_events::LocalEventStore;
use crate::orchestration::boards::is_swarm_command;
use crate::research::prompt_with_reports;
use crate::session::{Session, is_prompt_evidence};

pub struct MessageToSend<'a> {
    pub store: &'a LocalEventStore,
    pub logical_session_id: Uuid,
    pub turn_id: Option<Uuid>,
    pub local_cwd: Option<&'a Path>,
    pub text: &'a str,
}

pub async fn prompt_with_owed_context(
    session: &mut Session,
    message: MessageToSend<'_>,
) -> anyhow::Result<String> {
    let timing = Timing::start(Operation::ContextAssembly);
    let session_id = message.logical_session_id.to_string();
    let prompt = assemble_prompt(session, message).await;
    timing.end(Timed {
        session_id: Some(&session_id),
        ..Timed::ended(&prompt)
    });
    prompt
}

async fn assemble_prompt(
    session: &mut Session,
    message: MessageToSend<'_>,
) -> anyhow::Result<String> {
    let MessageToSend {
        store,
        logical_session_id: id,
        turn_id,
        local_cwd,
        text,
    } = message;
    if !carries_context(text) {
        return Ok(text.to_owned());
    }
    let prompt = prompt_with_reports(store, id, turn_id, text).await;
    let before = last_event_before(store, id, turn_id).await?;
    let Some(owed) = owed_context(store, id, before).await? else {
        session.summary = None;
        return Ok(prompt);
    };
    let other_bytes = prompt.len() + session.unsent_instructions_bytes();
    let context = match owed {
        OwedContext::Conversation => conversation_beside(store, id, before, other_bytes).await?,
        OwedContext::Handoff => {
            let summary = session.take_summary_for_handoff(store, id).await?;
            let taken = other_bytes + summary.as_ref().map_or(0, String::len);
            let room = room_beside_prompt(store, id, before, taken).await?;
            let artifact = compile_handoff(store, id, local_cwd, before, room).await?;
            format_handoff(&artifact, summary.as_deref())?
        }
    };
    with_earlier_conversation(&context, &prompt)
}

pub(crate) fn carries_context(text: &str) -> bool {
    !text.trim_start().starts_with('/') || is_swarm_command(text)
}

async fn last_event_before(
    store: &LocalEventStore,
    id: Uuid,
    turn_id: Option<Uuid>,
) -> anyhow::Result<i64> {
    let head = store.head(id).await?;
    if turn_id.is_none() {
        return Ok(head);
    }
    let prompts = store.prompts_of_conversation(id).await?;
    let submitted = prompts.iter().find(|prompt| prompt.turn_id == turn_id);
    Ok(submitted.map_or(head, |prompt| prompt.seq - 1))
}

async fn owed_context(
    store: &LocalEventStore,
    id: Uuid,
    before: i64,
) -> anyhow::Result<Option<OwedContext>> {
    let Some((bound_seq, Some(owed))) = store.binding_of_native_session(id).await? else {
        return Ok(None);
    };
    let prompts = store.prompts_of_conversation(id).await?;
    let first_carrying = prompts.iter().find(|prompt| {
        prompt.seq > bound_seq
            && prompt.seq <= before
            && !prompt.steered
            && prompt.research.is_none()
            && carries_context(&prompt.text)
    });
    let Some(first) = first_carrying else {
        return Ok(Some(owed));
    };
    let delivered = was_delivered(store, id, first.seq, before).await?;
    Ok((!delivered).then_some(owed))
}

async fn was_delivered(
    store: &LocalEventStore,
    id: Uuid,
    first_prompt: i64,
    before: i64,
) -> anyhow::Result<bool> {
    let lead = id.to_string();
    let mut cursor = first_prompt - 1;
    let mut carrying = false;
    while cursor < before {
        let events = store.replay(id, cursor).await?;
        let Some(last) = events.last() else {
            break;
        };
        cursor = last.seq;
        for event in events.into_iter().filter(|event| event.seq <= before) {
            match &event.event {
                Event::PromptSubmitted {
                    text,
                    steered: false,
                    research,
                    ..
                } => carrying = research.is_none() && carries_context(text),
                Event::PromptFinished { .. } if carrying => return Ok(true),
                Event::PromptCancelled { .. } | Event::PromptFailed { .. } => carrying = false,
                Event::AgentUpdate { update } if carrying && shows_work(update) => {
                    return Ok(true);
                }
                Event::OrchestrationUpdate { session_id, update }
                    if carrying && *session_id == lead && shows_work(update) =>
                {
                    return Ok(true);
                }
                _ => {}
            }
        }
    }
    Ok(false)
}

fn shows_work(update: &Value) -> bool {
    update
        .get("sessionUpdate")
        .and_then(Value::as_str)
        .is_some_and(is_prompt_evidence)
}
