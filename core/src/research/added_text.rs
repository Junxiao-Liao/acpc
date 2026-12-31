use std::sync::{Mutex, MutexGuard, PoisonError};

use acpc_protocol::events::{Event, SessionEvent};
use tokio::sync::Notify;
use tokio::sync::broadcast::Receiver;
use tokio::sync::broadcast::error::RecvError;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::instructions::added_by_user;
use crate::orchestration::boards::is_pushed_post;
use crate::orchestration::control::ControlShared;
use crate::prompts;
use crate::turn_queue::TurnQueue;

#[derive(Default)]
enum AddedTextKind {
    #[default]
    Research,
    Orchestration,
    SubagentMessage,
}

#[derive(Default)]
pub(crate) struct AddedText {
    kind: AddedTextKind,
    waiting: Mutex<WaitingText>,
    arrived: Notify,
}

#[derive(Default)]
struct WaitingText {
    texts: Vec<String>,
    closed: bool,
}

impl AddedText {
    pub(crate) fn new_orchestration() -> Self {
        Self {
            kind: AddedTextKind::Orchestration,
            ..Self::default()
        }
    }

    pub(crate) fn new_subagent_message() -> Self {
        Self {
            kind: AddedTextKind::SubagentMessage,
            ..Self::default()
        }
    }

    pub(crate) fn add(&self, text: &str) -> bool {
        let mut waiting = self.waiting();
        if waiting.closed {
            return false;
        }
        waiting.texts.push(text.to_owned());
        drop(waiting);
        self.arrived.notify_one();
        true
    }

    pub(crate) fn take(&self) -> Option<String> {
        let texts = std::mem::take(&mut self.waiting().texts);
        for_the_lead(&self.kind, &texts)
    }

    pub(crate) fn take_or_close(&self) -> Option<String> {
        let texts = {
            let mut waiting = self.waiting();
            waiting.closed = waiting.texts.is_empty();
            std::mem::take(&mut waiting.texts)
        };
        for_the_lead(&self.kind, &texts)
    }

    pub(crate) fn format(&self, text: &str) -> String {
        if is_pushed_post(text) {
            return text.to_owned();
        }
        for_the_lead_single(&self.kind, text)
    }

    pub(crate) fn reopen(&self) {
        self.waiting().closed = false;
    }

    pub(crate) fn close(&self) {
        self.waiting().closed = true;
    }

    pub(crate) async fn arrived(&self) {
        self.arrived.notified().await;
    }

    fn waiting(&self) -> MutexGuard<'_, WaitingText> {
        self.waiting.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn for_the_lead(kind: &AddedTextKind, texts: &[String]) -> Option<String> {
    if texts.is_empty() {
        return None;
    }
    let (posts, messages): (Vec<&str>, Vec<&str>) = texts
        .iter()
        .map(String::as_str)
        .partition(|text| is_pushed_post(text));
    let messages =
        (!messages.is_empty()).then(|| for_the_lead_single(kind, &messages.join("\n\n")));
    let parts: Vec<String> = messages
        .into_iter()
        .chain(posts.into_iter().map(str::to_owned))
        .collect();
    Some(parts.join("\n\n"))
}

fn for_the_lead_single(kind: &AddedTextKind, text: &str) -> String {
    match kind {
        AddedTextKind::Research => added_by_user(text).unwrap_or_else(|_| text.to_owned()),
        AddedTextKind::Orchestration => prompts::render(
            "delegation/added_by_user.md",
            prompts::DELEGATION_ADDED_BY_USER,
            &[("text", text)],
        )
        .unwrap_or_else(|_| text.to_owned()),
        AddedTextKind::SubagentMessage => prompts::render(
            "delegation/message_from_parent.md",
            prompts::MESSAGE_FROM_PARENT,
            &[("text", text)],
        )
        .unwrap_or_else(|_| text.to_owned()),
    }
}

pub(super) async fn take_from_queue(
    queue: &TurnQueue,
    run: Uuid,
    added_text: &AddedText,
    over: &CancellationToken,
) {
    let events = queue.subscribe();
    take_from_events(queue, events, run, added_text, None, over).await;
}

pub(crate) async fn take_from_events(
    queue: &TurnQueue,
    mut events: Receiver<SessionEvent>,
    run: Uuid,
    added_text: &AddedText,
    live_control: Option<&ControlShared>,
    over: &CancellationToken,
) {
    while let Some(event) = over.run_until_cancelled(events.recv()).await {
        let (id, text) = match event {
            Ok(SessionEvent {
                event:
                    Event::PromptQueued {
                        turn_id,
                        text,
                        research: None,
                    },
                ..
            }) => (turn_id, text),
            Ok(_) | Err(RecvError::Lagged(_)) => continue,
            Err(RecvError::Closed) => return,
        };
        if let Some(control) = live_control
            && !control.has_live_assignments().await
        {
            continue;
        }
        if !queue.can_promote_waiting(run, id).await {
            continue;
        }
        if added_text.add(&text)
            && let Err(error) = queue.promote_waiting(run, id).await
        {
            crate::diagnostics::log_error(
                "research",
                "added_text_not_recorded",
                format!("{error:#}"),
                &crate::diagnostics::LogFields::new(),
            );
        }
    }
}
