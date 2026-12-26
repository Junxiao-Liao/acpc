use std::path::PathBuf;

use acpc_core::LocalEventStore;
use rust_i18n::t;
use uuid::Uuid;

use crate::strings::app;
use crate::tui_app::render_transcript::plan_text;
use crate::tui_app::state::{TranscriptItem, TuiState};
use crate::tui_app::transcript_copy::answer_text;
use crate::tui_app::worker_transcript_rows::{dispatch_prefix, flush_worker_streaming};

pub(crate) struct StoredConversation {
    pub markdown: String,
    pub turns: usize,
}

pub(crate) async fn stored_conversation(
    store: &LocalEventStore,
    logical_session_id: Uuid,
) -> anyhow::Result<StoredConversation> {
    let mut shown = Box::new(TuiState::new(PathBuf::new()));
    shown.session.logical_session_id = Some(logical_session_id);
    loop {
        let events = store
            .replay(logical_session_id, shown.session.last_seq)
            .await?;
        if events.is_empty() {
            break;
        }
        for event in &events {
            shown.apply_historical_event(event);
        }
    }
    let writing: Vec<String> = shown.streaming.worker_streaming.keys().cloned().collect();
    for worker in writing {
        flush_worker_streaming(&mut shown, &worker);
    }
    shown.flush_streaming();
    let rows = &shown.streaming.transcript;
    let is_prompt = |row: &&TranscriptItem| matches!(row, TranscriptItem::User(_));
    Ok(StoredConversation {
        markdown: conversation_markdown(&shown),
        turns: rows.iter().filter(is_prompt).count(),
    })
}

fn conversation_markdown(shown: &TuiState) -> String {
    let names_speakers = shown.delegates_work();
    let mut speaker = None;
    let mut blocks = Vec::new();
    for item in &shown.streaming.transcript {
        let Some(block) = item_markdown(shown, item) else {
            continue;
        };
        match item {
            TranscriptItem::Assistant { actor, .. } | TranscriptItem::Tool { actor, .. } => {
                if names_speakers && speaker != actor.as_ref() {
                    speaker = actor.as_ref();
                    blocks.extend(speaker.map(|name| format!("### {name}")));
                }
            }
            _ => speaker = None,
        }
        blocks.push(block);
    }
    blocks.join("\n\n")
}

fn item_markdown(shown: &TuiState, item: &TranscriptItem) -> Option<String> {
    if let Some(answer) = answer_text(shown, item) {
        return Some(answer.trim_end().to_owned());
    }
    match item {
        TranscriptItem::User(text) => {
            Some(t!(app::EXPORT_USER_SECTION, text = text.trim()).into_owned())
        }
        TranscriptItem::Tool { title, status, .. } => {
            let title = title.lines().next().unwrap_or_default().trim();
            Some(format!("- {title} [{status}]"))
        }
        TranscriptItem::WorkerAnchor(worker) => first_task(shown, worker),
        TranscriptItem::Plan(steps) => Some(plan_text(steps)),
        TranscriptItem::System(text) | TranscriptItem::Error(text) => {
            Some(format!("· {}", text.trim_end()))
        }
        TranscriptItem::Assistant { .. }
        | TranscriptItem::Thought { .. }
        | TranscriptItem::Research(_) => None,
    }
}

fn first_task(shown: &TuiState, worker: &str) -> Option<String> {
    let key = shown.worker_key_for_session(worker)?;
    let node = shown.streaming.workers.get(&key)?;
    let task = node.messages.iter().find(|message| message.dispatched)?;
    Some(format!("· {}{}", dispatch_prefix(&node.name), task.text))
}
