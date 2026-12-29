use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Weak};
use std::time::Duration;

use acpc_core::approvals::BrokerCard;
use acpc_core::{LiveSession, LocalEventStore};
use acpc_protocol::events::Event;
use acpc_protocol::orchestration::ResearchRequest;
use axum::http::StatusCode;
use rust_i18n::t;
use serde_json::{Value, json};
use tokio::sync::{Mutex, OwnedSemaphorePermit, Semaphore, watch};
use tokio::time::Instant;
use tokio_util::task::AbortOnDropHandle;
use uuid::Uuid;

use super::giving_way::make_room_when_somebody_waits;
use super::strings::{
    NO_MODEL_TO_USE, SECRET_CHAT_LAUNCH_FAILED, SECRET_CHAT_LIMIT_REACHED, SECRET_CHAT_NOT_FOUND,
    SECRET_CHAT_RECORDING_FAILED, SECRET_PUSH_APPROVAL_TITLE, SECRET_PUSH_INPUT_TITLE, SERVER_BUSY,
};
use crate::hosted_runtime::{AgentPlace, AgentStart, HostedRuntime};
use crate::local_routes::live_changes::LiveChanges;
use crate::server_log::write_failure;
use crate::strings::{PROMPT_NOT_ACCEPTED, PUSH_REVIEW_BODY};
use crate::web_push::WebPushService;
use crate::{ApiError, DetailedError};

const CHATS_PER_OWNER: usize = 32;
const ABANDONED_AFTER: Duration = Duration::from_secs(24 * 60 * 60);
const LONGEST_WAIT_FOR_MEMORY: Duration = Duration::from_secs(60);
const TIME_BETWEEN_SWEEPS: Duration = Duration::from_secs(10 * 60);
const LONGEST_TITLE: usize = 80;

#[derive(Clone)]
pub(crate) struct SecretChats {
    inner: Arc<Inner>,
}

pub(super) struct Inner {
    runtime: HostedRuntime,
    web_push: Option<WebPushService>,
    places: Mutex<HashMap<String, Arc<Semaphore>>>,
    pub(super) sessions: Mutex<BTreeMap<Uuid, Chat>>,
    pub(super) live: LiveChanges,
}

pub(super) struct Chat {
    pub(super) owner: String,
    title: Option<String>,
    session: LiveSession,
    store: LocalEventStore,
    closed: watch::Sender<bool>,
    pub(super) last_used: Instant,
    _place: OwnedSemaphorePermit,
    _memory: AgentPlace,
    _push_watcher: AbortOnDropHandle<()>,
}

impl Chat {
    fn is_followed(&self) -> bool {
        self.closed.receiver_count() > 0
    }

    pub(super) async fn stop(self) {
        self.closed.send_replace(true);
        self.session.stop().await;
    }
}

pub(super) struct SeenChat {
    pub(super) id: Uuid,
    pub(super) session: LiveSession,
    pub(super) is_followed: bool,
    pub(super) last_used: Instant,
}

impl SeenChat {
    async fn is_in_use(&self) -> bool {
        self.is_followed || !self.session.is_idle().await
    }
}

impl Inner {
    pub(super) async fn chats_seen_now(&self, belongs: impl Fn(&Chat) -> bool) -> Vec<SeenChat> {
        self.sessions
            .lock()
            .await
            .iter()
            .filter(|(_, chat)| belongs(chat))
            .map(|(id, chat)| SeenChat {
                id: *id,
                session: chat.session.clone(),
                is_followed: chat.is_followed(),
                last_used: chat.last_used,
            })
            .collect()
    }

    async fn take_if_still_unused(&self, seen: &SeenChat) -> Option<Chat> {
        let mut sessions = self.sessions.lock().await;
        sessions
            .get(&seen.id)
            .is_some_and(|chat| chat.last_used == seen.last_used && !chat.is_followed())
            .then(|| sessions.remove(&seen.id))
            .flatten()
    }

    pub(super) async fn note_use(&self, id: Uuid, now: Instant) {
        if let Some(chat) = self.sessions.lock().await.get_mut(&id) {
            chat.last_used = chat.last_used.max(now);
        }
    }

    async fn take_abandoned(&self) -> Vec<Chat> {
        let now = Instant::now();
        let mut abandoned = Vec::new();
        for seen in self.chats_seen_now(|_| true).await {
            if seen.is_in_use().await {
                self.note_use(seen.id, now).await;
            } else if now.duration_since(seen.last_used) >= ABANDONED_AFTER {
                abandoned.extend(self.take_if_still_unused(&seen).await);
            }
        }
        abandoned
    }
}

impl SecretChats {
    pub(crate) fn subscribe_live(&self, owner: &str) -> watch::Receiver<()> {
        self.inner.live.watch(owner)
    }

    fn notify_live(&self, owner: &str) {
        self.inner.live.notify(owner);
    }

    pub(crate) fn new(runtime: HostedRuntime, web_push: Option<WebPushService>) -> Self {
        let inner = Arc::new(Inner {
            runtime,
            web_push,
            places: Mutex::default(),
            sessions: Mutex::default(),
            live: LiveChanges::default(),
        });
        tokio::spawn(end_abandoned_chats(Arc::downgrade(&inner)));
        tokio::spawn(make_room_when_somebody_waits(
            inner.runtime.places().somebody_waits(),
            Arc::downgrade(&inner),
        ));
        Self { inner }
    }

    pub(super) async fn create(&self, owner: String) -> Result<Uuid, DetailedError> {
        let place = self.place_for(&owner).await?;
        let offers = self.inner.runtime.offers_for(&owner);
        let (harness, start) = AgentStart::free_choice(&offers)
            .ok_or(ApiError(StatusCode::CONFLICT, NO_MODEL_TO_USE))?;
        let memory = self.memory_for(&owner, start.target.memory_mb).await?;
        let research_agents = self.inner.runtime.research_agents(harness, start.target);
        let id = Uuid::new_v4();
        let recording_failed = || {
            ApiError(
                StatusCode::INTERNAL_SERVER_ERROR,
                SECRET_CHAT_RECORDING_FAILED,
            )
        };
        let store = LocalEventStore::open_ephemeral()
            .await
            .map_err(|_| recording_failed())?;
        let session = self.inner.runtime.start(start).await.map_err(|error| {
            let reason = format!("{error:#}");
            write_failure(&t!(SECRET_CHAT_LAUNCH_FAILED), &reason);
            DetailedError::because(
                StatusCode::INTERNAL_SERVER_ERROR,
                SECRET_CHAT_LAUNCH_FAILED,
                reason,
            )
        })?;
        let binding = Event::HarnessBound {
            harness_id: "hosted".to_owned(),
            native_session_id: session.native_id.clone(),
            cwd: Some("/workspace".to_owned()),
            model_id: session.controls().current_model.clone(),
            context_owed: None,
        };
        let recorded = async {
            store.create(id, "/workspace").await?;
            store.append(id, binding).await?;
            Ok::<(), anyhow::Error>(())
        }
        .await;
        if recorded.is_err() {
            session.shutdown().await;
            return Err(recording_failed().into());
        }
        let push_watcher = tokio::spawn(watch_decisions(
            store.clone(),
            id,
            self.inner.web_push.clone(),
            owner.clone(),
            self.inner.live.clone(),
        ));
        let chat = Chat {
            owner: owner.clone(),
            title: None,
            session: LiveSession::start_ephemeral(session, store.clone(), id, research_agents),
            store,
            closed: watch::Sender::new(false),
            last_used: Instant::now(),
            _place: place,
            _memory: memory,
            _push_watcher: AbortOnDropHandle::new(push_watcher),
        };
        self.inner.sessions.lock().await.insert(id, chat);
        self.notify_live(&owner);
        Ok(id)
    }

    async fn memory_for(&self, owner: &str, memory_mb: u64) -> Result<AgentPlace, ApiError> {
        let runtime = &self.inner.runtime;
        let place = runtime.places().take(owner, memory_mb, |_| {});
        tokio::time::timeout(LONGEST_WAIT_FOR_MEMORY, place)
            .await
            .map_err(|_| ApiError(StatusCode::SERVICE_UNAVAILABLE, SERVER_BUSY))
    }

    async fn place_for(&self, owner: &str) -> Result<OwnedSemaphorePermit, ApiError> {
        let places = Arc::clone(
            self.inner
                .places
                .lock()
                .await
                .entry(owner.to_owned())
                .or_insert_with(|| Arc::new(Semaphore::new(CHATS_PER_OWNER))),
        );
        loop {
            if let Ok(place) = Arc::clone(&places).try_acquire_owned() {
                return Ok(place);
            }
            let unused = self
                .longest_unused(owner)
                .await
                .ok_or(ApiError(StatusCode::CONFLICT, SECRET_CHAT_LIMIT_REACHED))?;
            unused.stop().await;
        }
    }

    async fn longest_unused(&self, owner: &str) -> Option<Chat> {
        let mut chats = self.inner.chats_seen_now(|chat| chat.owner == owner).await;
        chats.sort_by_key(|seen| seen.last_used);
        for seen in chats {
            if seen.is_in_use().await {
                continue;
            }
            let unused = self.inner.take_if_still_unused(&seen).await;
            if unused.is_some() {
                return unused;
            }
        }
        None
    }

    pub(crate) async fn stop_all(&self) {
        let sessions = std::mem::take(&mut *self.inner.sessions.lock().await);
        stop_chats(sessions.into_values()).await;
    }

    pub(crate) async fn end_all_of(&self, owner: &str) {
        let ended: Vec<_> = self
            .inner
            .sessions
            .lock()
            .await
            .extract_if(.., |_, chat| chat.owner == owner)
            .map(|(_, chat)| chat)
            .collect();
        stop_chats(ended).await;
    }

    pub(super) async fn list(&self, owner: &str) -> Vec<Value> {
        self.inner
            .sessions
            .lock()
            .await
            .iter()
            .filter(|(_, chat)| chat.owner == owner)
            .map(|(id, chat)| json!({"id": id, "title": chat.title}))
            .collect()
    }

    async fn using<T>(
        &self,
        id: Uuid,
        owner: &str,
        use_chat: impl FnOnce(&mut Chat) -> T,
    ) -> Result<T, ApiError> {
        let mut sessions = self.inner.sessions.lock().await;
        let chat = sessions
            .get_mut(&id)
            .filter(|chat| chat.owner == owner)
            .ok_or(ApiError(StatusCode::NOT_FOUND, SECRET_CHAT_NOT_FOUND))?;
        chat.last_used = Instant::now();
        Ok(use_chat(chat))
    }

    pub(super) async fn find(
        &self,
        id: Uuid,
        owner: &str,
    ) -> Result<(LiveSession, LocalEventStore), ApiError> {
        self.using(id, owner, |chat| (chat.session.clone(), chat.store.clone()))
            .await
    }

    pub(super) async fn submit(
        &self,
        id: Uuid,
        owner: &str,
        text: String,
        research: Option<ResearchRequest>,
    ) -> Result<Uuid, DetailedError> {
        let (session, _) = self.find(id, owner).await?;
        let title = title_of(&text);
        let turn = session
            .submit_prompt(text, research)
            .await
            .map_err(|error| {
                DetailedError::because(StatusCode::CONFLICT, PROMPT_NOT_ACCEPTED, error)
            })?;
        let named = self
            .using(id, owner, |chat| {
                let unnamed = chat.title.is_none();
                chat.title = chat.title.take().or(title);
                unnamed && chat.title.is_some()
            })
            .await;
        if named.is_ok_and(|named| named) {
            self.notify_live(owner);
        }
        Ok(turn)
    }

    pub(super) async fn stream_store(
        &self,
        id: Uuid,
        owner: &str,
    ) -> Result<(LocalEventStore, watch::Receiver<bool>), ApiError> {
        self.using(id, owner, |chat| {
            (chat.store.clone(), chat.closed.subscribe())
        })
        .await
    }

    pub(crate) async fn attention(&self, owner: &str) -> Vec<Value> {
        let entries = {
            let sessions = self.inner.sessions.lock().await;
            sessions
                .iter()
                .filter(|(_, chat)| chat.owner == owner)
                .map(|(id, chat)| (*id, chat.session.clone()))
                .collect::<Vec<_>>()
        };
        let mut output = Vec::new();
        for (id, session) in entries {
            for card in session.broker().cards().await {
                output.push(match card {
                    BrokerCard::Permission(card) => json!({
                        "kind": "secret",
                        "id": id,
                        "decision_id": card.decision_id,
                        "type": "permission",
                        "origin": card.origin,
                    }),
                    BrokerCard::Form(view) => json!({
                        "kind": "secret",
                        "id": id,
                        "decision_id": view.card.decision_id,
                        "type": "form",
                    }),
                });
            }
        }
        output
    }

    pub(super) async fn close(&self, id: Uuid, owner: &str) -> Result<(), ApiError> {
        let entry = {
            let mut sessions = self.inner.sessions.lock().await;
            if sessions.get(&id).is_some_and(|chat| chat.owner == owner) {
                sessions.remove(&id)
            } else {
                None
            }
        };
        let Some(entry) = entry else {
            return Err(ApiError(StatusCode::NOT_FOUND, SECRET_CHAT_NOT_FOUND));
        };
        entry.stop().await;
        self.notify_live(owner);
        Ok(())
    }
}

fn title_of(text: &str) -> Option<String> {
    let line = text.lines().map(str::trim).find(|line| !line.is_empty())?;
    let clean: String = line.chars().filter(|ch| !ch.is_control()).collect();
    if clean.chars().count() <= LONGEST_TITLE {
        return Some(clean);
    }
    let start: String = clean.chars().take(LONGEST_TITLE - 1).collect();
    Some(format!("{}…", start.trim_end()))
}

async fn stop_chats(chats: impl IntoIterator<Item = Chat>) {
    futures_util::future::join_all(chats.into_iter().map(Chat::stop)).await;
}

async fn end_abandoned_chats(inner: Weak<Inner>) {
    loop {
        tokio::time::sleep(TIME_BETWEEN_SWEEPS).await;
        let Some(inner) = inner.upgrade() else {
            return;
        };
        for chat in inner.take_abandoned().await {
            let owner = chat.owner.clone();
            chat.stop().await;
            inner.live.notify(&owner);
        }
    }
}

async fn watch_decisions(
    store: LocalEventStore,
    id: Uuid,
    push: Option<WebPushService>,
    owner: String,
    live: LiveChanges,
) {
    let Ok(mut subscription) = store.subscribe(id, 0).await else {
        return;
    };
    while let Ok(batch) = subscription.next_batch().await {
        for item in batch.iter() {
            if matches!(
                item.event,
                Event::PermissionRequested { .. }
                    | Event::ElicitationRequested { .. }
                    | Event::PermissionResolved { .. }
                    | Event::PermissionWithdrawn { .. }
                    | Event::ElicitationResolved { .. }
            ) {
                live.notify(&owner);
            }
            let (title, decision_id) = match &item.event {
                Event::PermissionRequested { card } => {
                    (SECRET_PUSH_APPROVAL_TITLE, card.decision_id)
                }
                Event::ElicitationRequested { card } => (SECRET_PUSH_INPUT_TITLE, card.decision_id),
                _ => continue,
            };
            if let Some(push) = &push {
                push.notify_owner(
                    &owner,
                    t!(title).into_owned(),
                    t!(PUSH_REVIEW_BODY).into_owned(),
                    decision_id,
                );
            }
        }
    }
}
