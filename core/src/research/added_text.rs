use std::sync::{Mutex, MutexGuard, PoisonError};

use acpc_protocol::events::{Event, SessionEvent};
use tokio::sync::Notify;
use tokio::sync::broadcast::error::RecvError;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::instructions::added_by_user;
use crate::turn_queue::TurnQueue;

#[derive(Default)]
pub(crate) struct AddedText {
    waiting: Mutex<WaitingText>,
    arrived: Notify,
}

#[derive(Default)]
struct WaitingText {
    texts: Vec<String>,
    closed: bool,
}

impl AddedText {
    pub(super) fn add(&self, text: &str) -> bool {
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
        for_the_lead(&texts)
    }

    pub(super) fn take_or_close(&self) -> Option<String> {
        let texts = {
            let mut waiting = self.waiting();
            waiting.closed = waiting.texts.is_empty();
            std::mem::take(&mut waiting.texts)
        };
        for_the_lead(&texts)
    }

    pub(super) fn reopen(&self) {
        self.waiting().closed = false;
    }

    pub(super) fn close(&self) {
        self.waiting().closed = true;
    }

    pub(crate) async fn arrived(&self) {
        self.arrived.notified().await;
    }

    fn waiting(&self) -> MutexGuard<'_, WaitingText> {
        self.waiting.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn for_the_lead(texts: &[String]) -> Option<String> {
    if texts.is_empty() {
        return None;
    }
    let text = texts.join("\n\n");
    Some(added_by_user(&text).unwrap_or(text))
}

pub(super) async fn take_from_queue(
    queue: &TurnQueue,
    run: Uuid,
    added_text: &AddedText,
    over: &CancellationToken,
) {
    let mut events = queue.subscribe();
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
        let front = queue.waiting_front().await;
        if front.is_some_and(|front| front.id == id)
            && added_text.add(&text)
            && let Err(error) = queue.promote_waiting_front(run, &text).await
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
