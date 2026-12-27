use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use acpc_protocol::events::Event;
use axum::http::StatusCode;
use tokio::sync::watch;
use tokio::time::timeout;
use uuid::Uuid;

use crate::ApiError;
use crate::cloud_catalog::chat_turns::preview::{AttemptState, Preview};
use crate::cloud_catalog::strings::{CHAT_NOT_FOUND, CHAT_TURN_ALREADY_RUNNING};
use crate::cloud_catalog::turn::{StopReason, TurnStop};

const TIME_TO_SAVE_AT_HOST_STOP: Duration = Duration::from_secs(20);

type ChatKey = (String, Uuid);

#[derive(Clone)]
pub(crate) struct LiveTurns {
    chats: Arc<Mutex<HashMap<ChatKey, LiveChat>>>,
    ended: watch::Sender<()>,
}

struct LiveChat {
    preview: watch::Sender<Preview>,
    state: ChatState,
}

enum ChatState {
    Quiet,
    Running(TurnStop),
    Closed,
}

pub(crate) struct LiveTurn {
    turns: LiveTurns,
    chat: ChatKey,
    preview: watch::Sender<Preview>,
    pub stop: TurnStop,
}

pub(crate) struct ClosedChat {
    turns: LiveTurns,
    chat: ChatKey,
}

impl LiveChat {
    fn quiet() -> Self {
        Self {
            preview: watch::Sender::new(Preview::idle()),
            state: ChatState::Quiet,
        }
    }

    fn stop(&self) -> Option<&TurnStop> {
        match &self.state {
            ChatState::Running(stop) => Some(stop),
            ChatState::Quiet | ChatState::Closed => None,
        }
    }
}

impl Default for LiveTurns {
    fn default() -> Self {
        Self {
            chats: Arc::default(),
            ended: watch::Sender::new(()),
        }
    }
}

impl LiveTurns {
    fn chats(&self) -> MutexGuard<'_, HashMap<ChatKey, LiveChat>> {
        self.chats
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub(crate) fn begin(
        &self,
        owner: &str,
        chat: Uuid,
        first: Preview,
    ) -> Result<LiveTurn, ApiError> {
        let key = (owner.to_owned(), chat);
        let mut chats = self.chats();
        let live = chats.entry(key.clone()).or_insert_with(LiveChat::quiet);
        match live.state {
            ChatState::Quiet => {}
            ChatState::Running(_) => {
                return Err(ApiError(StatusCode::CONFLICT, CHAT_TURN_ALREADY_RUNNING));
            }
            ChatState::Closed => return Err(ApiError(StatusCode::NOT_FOUND, CHAT_NOT_FOUND)),
        }
        let stop = TurnStop::default();
        live.state = ChatState::Running(stop.clone());
        live.preview.send_modify(|preview| preview.replace(first));
        Ok(LiveTurn {
            turns: self.clone(),
            chat: key,
            preview: live.preview.clone(),
            stop,
        })
    }

    pub(crate) fn subscribe(&self, owner: &str, chat: Uuid) -> (watch::Receiver<Preview>, bool) {
        let mut chats = self.chats();
        let live = chats
            .entry((owner.to_owned(), chat))
            .or_insert_with(LiveChat::quiet);
        (live.preview.subscribe(), live.stop().is_some())
    }

    pub(crate) fn unsubscribed(&self, owner: &str, chat: Uuid) {
        self.forget_if_unused(&mut self.chats(), &(owner.to_owned(), chat));
    }

    fn forget_if_unused(&self, chats: &mut HashMap<ChatKey, LiveChat>, chat: &ChatKey) {
        let is_unused = chats.get(chat).is_some_and(|live| {
            matches!(live.state, ChatState::Quiet) && live.preview.receiver_count() == 0
        });
        if is_unused {
            chats.remove(chat);
        }
    }

    pub(crate) fn state(&self, owner: &str, chat: Uuid, attempt: Uuid) -> Option<AttemptState> {
        let chats = self.chats();
        let live = chats.get(&(owner.to_owned(), chat))?;
        live.stop()?;
        let preview = live.preview.borrow();
        preview.belongs_to(attempt).then(|| preview.state())
    }

    pub(crate) fn stop_attempt(&self, owner: &str, chat: Uuid, attempt: Uuid) -> bool {
        let chats = self.chats();
        let stop = chats
            .get(&(owner.to_owned(), chat))
            .filter(|live| live.preview.borrow().belongs_to(attempt))
            .and_then(LiveChat::stop);
        if let Some(stop) = stop {
            stop.request(StopReason::Person);
        }
        stop.is_some()
    }

    pub(crate) fn stop_all_of(&self, owner: &str) {
        self.chats()
            .iter()
            .filter(|((belongs_to, _), _)| belongs_to == owner)
            .filter_map(|(_, live)| live.stop())
            .for_each(|stop| stop.request(StopReason::Person));
    }

    pub(crate) async fn close(&self, owner: &str, chat: Uuid) -> ClosedChat {
        let chat = (owner.to_owned(), chat);
        let mut ended = self.ended.subscribe();
        loop {
            if self.try_close(&chat) {
                return ClosedChat {
                    turns: self.clone(),
                    chat,
                };
            }
            let _ = ended.changed().await;
        }
    }

    fn try_close(&self, chat: &ChatKey) -> bool {
        let mut chats = self.chats();
        let live = chats.entry(chat.clone()).or_insert_with(LiveChat::quiet);
        match &live.state {
            ChatState::Quiet => {
                live.state = ChatState::Closed;
                true
            }
            ChatState::Running(stop) => {
                stop.request(StopReason::Person);
                false
            }
            ChatState::Closed => false,
        }
    }

    pub(crate) async fn end_all(&self) {
        let mut ended = self.ended.subscribe();
        let all_ended = async {
            while self.stop_all() {
                let _ = ended.changed().await;
            }
        };
        let _ = timeout(TIME_TO_SAVE_AT_HOST_STOP, all_ended).await;
    }

    fn stop_all(&self) -> bool {
        self.chats()
            .values()
            .filter_map(LiveChat::stop)
            .map(|stop| stop.request(StopReason::HostStop))
            .count()
            > 0
    }

    fn reopen(&self, chat: &ChatKey) {
        let mut chats = self.chats();
        if let Some(live) = chats.get_mut(chat) {
            live.state = ChatState::Quiet;
        }
        self.forget_if_unused(&mut chats, chat);
        drop(chats);
        self.ended.send_replace(());
    }
}

impl LiveTurn {
    pub(crate) fn status(&self, status: &'static str) {
        self.preview.send_modify(|preview| preview.status = status);
    }

    pub(crate) fn wait_behind(&self, others: usize) {
        self.preview
            .send_modify(|preview| preview.wait_behind(others));
    }

    pub(crate) fn show_text(&self, text: &str) {
        self.preview.send_modify(|preview| preview.show_text(text));
    }

    pub(crate) fn show_research(&self, event: &Event) {
        self.preview
            .send_modify(|preview| preview.show_research(event.clone()));
    }

    pub(crate) fn finish(&self, status: &'static str, head: i64, error: Option<String>) {
        self.preview
            .send_modify(|preview| preview.finish(status, head, error));
    }
}

impl Drop for LiveTurn {
    fn drop(&mut self) {
        self.preview
            .send_if_modified(Preview::end_without_known_outcome);
        self.turns.reopen(&self.chat);
    }
}

impl Drop for ClosedChat {
    fn drop(&mut self) {
        self.turns.reopen(&self.chat);
    }
}
