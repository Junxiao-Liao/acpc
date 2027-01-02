use std::sync::{Mutex, MutexGuard, PoisonError};

use acpc_protocol::events::{Event, SessionEvent};
use tokio::sync::Notify;
use tokio::sync::broadcast::Receiver;
use tokio::sync::broadcast::error::RecvError;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::instructions::added_by_user;
use crate::orchestration::boards::PushedPost;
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

pub(crate) enum Added {
    Message(String),
    Post(PushedPost),
}

impl From<&str> for Added {
    fn from(message: &str) -> Self {
        Self::Message(message.to_owned())
    }
}

impl From<PushedPost> for Added {
    fn from(post: PushedPost) -> Self {
        Self::Post(post)
    }
}

#[derive(Default)]
pub(crate) struct AddedText {
    kind: AddedTextKind,
    waiting: Mutex<WaitingText>,
    arrived: Notify,
}

#[derive(Default)]
struct WaitingText {
    added: Vec<Added>,
    taken_posts: Vec<PushedPost>,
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

    pub(crate) fn add(&self, added: impl Into<Added>) -> bool {
        let mut waiting = self.waiting();
        if waiting.closed {
            return false;
        }
        waiting.added.push(added.into());
        drop(waiting);
        self.arrived.notify_one();
        true
    }

    pub(crate) async fn take(&self) -> Option<String> {
        let added = self.waiting().take();
        self.shown(added).await
    }

    pub(crate) async fn take_or_close(&self) -> Option<String> {
        loop {
            let added = self.waiting().take_or_close();
            if added.is_empty() {
                return None;
            }
            if let Some(text) = self.shown(added).await {
                return Some(text);
            }
        }
    }

    pub(crate) fn take_messages_or_close(&self) -> Option<String> {
        let (messages, _) = messages_and_posts(self.waiting().take_or_close());
        for_the_lead(&self.kind, &messages)
    }

    pub(crate) async fn taken_text_is_sent(&self) {
        let posts = std::mem::take(&mut self.waiting().taken_posts);
        for post in posts {
            post.received().await;
        }
    }

    async fn shown(&self, added: Vec<Added>) -> Option<String> {
        let (messages, posts) = messages_and_posts(added);
        let mut parts = Vec::from_iter(for_the_lead(&self.kind, &messages));
        let mut texts = Vec::with_capacity(posts.len());
        for post in &posts {
            texts.push(post.shown_if_unread(posts.iter()).await);
        }
        for (post, text) in posts.into_iter().zip(texts) {
            if let Some(text) = text {
                parts.push(text);
                self.waiting().taken_posts.push(post);
            }
        }
        (!parts.is_empty()).then(|| parts.join("\n\n"))
    }

    pub(crate) fn format(&self, text: &str) -> String {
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

impl WaitingText {
    fn take(&mut self) -> Vec<Added> {
        std::mem::take(&mut self.taken_posts)
            .into_iter()
            .map(Added::Post)
            .chain(std::mem::take(&mut self.added))
            .collect()
    }

    fn take_or_close(&mut self) -> Vec<Added> {
        let added = self.take();
        self.closed = added.is_empty();
        added
    }
}

fn messages_and_posts(added: Vec<Added>) -> (Vec<String>, Vec<PushedPost>) {
    let mut messages = Vec::new();
    let mut posts = Vec::new();
    for added in added {
        match added {
            Added::Message(message) => messages.push(message),
            Added::Post(post) => posts.push(post),
        }
    }
    (messages, posts)
}

fn for_the_lead(kind: &AddedTextKind, messages: &[String]) -> Option<String> {
    (!messages.is_empty()).then(|| for_the_lead_single(kind, &messages.join("\n\n")))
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
    for turn in queue.waiting_since_start(run).await {
        if turn.research.is_none() {
            add_to_run(queue, run, turn.id, &turn.text, added_text).await;
        }
    }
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
        add_to_run(queue, run, id, &text, added_text).await;
    }
}

async fn add_to_run(queue: &TurnQueue, run: Uuid, id: Uuid, text: &str, added_text: &AddedText) {
    if queue.can_promote_waiting(run, id).await
        && added_text.add(text)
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
