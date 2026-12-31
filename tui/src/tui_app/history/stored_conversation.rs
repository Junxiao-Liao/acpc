use std::path::PathBuf;

use acpc_core::LocalEventStore;
use acpc_core::local_events::branch::BranchPoint;
use rust_i18n::t;

use crate::strings::app;
use crate::tui_app::board_summary::swarm_markdown;
use crate::tui_app::render_transcript::plan_text;
use crate::tui_app::state::{TranscriptItem, TuiState};
use crate::tui_app::transcript_copy::answer_text;
use crate::tui_app::worker_tree::{WorkerMessage, WorkerNode, worker_error_detail};
use crate::worker_status::WorkerStatus;

pub(crate) struct StoredConversation {
    pub markdown: String,
    pub turns: usize,
}

pub(crate) async fn stored_conversation(
    store: &LocalEventStore,
    conversation: BranchPoint,
) -> anyhow::Result<StoredConversation> {
    let mut shown = Box::new(TuiState::new(PathBuf::new()));
    shown.session.logical_session_id = Some(conversation.session);
    loop {
        let events = store
            .replay(conversation.session, shown.session.last_seq)
            .await?;
        let mut wanted = events
            .iter()
            .take_while(|event| event.seq <= conversation.up_to_seq)
            .peekable();
        if wanted.peek().is_none() {
            break;
        }
        for event in wanted {
            shown.apply_historical_event(event);
        }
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
    let mut speaker = None;
    let mut blocks = Vec::new();
    for item in &shown.streaming.transcript {
        let Some(block) = item_markdown(shown, item) else {
            continue;
        };
        match item {
            TranscriptItem::Assistant { actor, .. } => {
                name_speaker(&mut blocks, &mut speaker, actor.as_ref());
            }
            TranscriptItem::Tool(call) => {
                name_speaker(&mut blocks, &mut speaker, call.actor.as_ref());
            }
            _ => speaker = None,
        }
        blocks.push(block);
    }
    blocks.join("\n\n")
}

fn name_speaker<'a>(
    blocks: &mut Vec<String>,
    speaker: &mut Option<&'a String>,
    actor: Option<&'a String>,
) {
    if *speaker != actor {
        *speaker = actor;
        blocks.extend(actor.iter().map(|name| format!("### {name}")));
    }
}

fn item_markdown(shown: &TuiState, item: &TranscriptItem) -> Option<String> {
    if let Some(answer) = answer_text(shown, item) {
        return Some(answer.trim_end().to_owned());
    }
    match item {
        TranscriptItem::User(text) => {
            Some(t!(app::EXPORT_USER_SECTION, text = text.trim()).into_owned())
        }
        TranscriptItem::Tool(call) => {
            let title = call.title.lines().next().unwrap_or_default().trim();
            Some(format!("- {title} [{}]", call.status))
        }
        TranscriptItem::WorkerAnchor(worker) => worker_section(shown, worker),
        TranscriptItem::Swarm(name) => swarm_markdown(shown, name),
        TranscriptItem::Plan(steps) => Some(plan_text(steps)),
        TranscriptItem::System(text) | TranscriptItem::Error(text) => {
            Some(format!("· {}", text.trim_end()))
        }
        TranscriptItem::Assistant { .. }
        | TranscriptItem::Thought { .. }
        | TranscriptItem::WorkerMessage(_)
        | TranscriptItem::Research(_) => None,
    }
}

fn worker_section(shown: &TuiState, worker: &str) -> Option<String> {
    let key = shown.worker_key_for_session(worker)?;
    let node = shown.streaming.workers.get(&key)?;
    let messages = node
        .messages
        .iter()
        .map(|message| message_markdown(node, message));
    let section = std::iter::once(format!("### {}", node.name))
        .chain(messages)
        .chain(unreported_end(node))
        .collect::<Vec<_>>();
    Some(section.join("\n\n"))
}

fn message_markdown(node: &WorkerNode, message: &WorkerMessage) -> String {
    let text = node.whole_report(&message.text).trim();
    if message.dispatched {
        let quoted = |line: &str| format!("> {line}").trim_end().to_owned();
        text.lines().map(quoted).collect::<Vec<_>>().join("\n")
    } else {
        text.to_owned()
    }
}

fn unreported_end(node: &WorkerNode) -> Option<String> {
    let failure = worker_error_detail(node);
    let is_reported = node.report.contains(failure.as_str());
    match node.status {
        WorkerStatus::Failed if !is_reported => Some(format!("· {failure}")),
        WorkerStatus::Failed | WorkerStatus::Cancelled if node.report.is_empty() => {
            Some(format!("· {}", node.status.label()))
        }
        _ => None,
    }
}
