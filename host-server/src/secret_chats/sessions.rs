use std::collections::BTreeMap;
use std::sync::{Arc, Weak};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use acpc_core::approvals::BrokerCard;
use acpc_core::{LiveSession, LocalEventStore};
use acpc_protocol::events::Event;
use axum::http::StatusCode;
use rust_i18n::t;
use tokio::sync::{Mutex, OwnedSemaphorePermit, Semaphore, oneshot, watch};
use uuid::Uuid;

use super::strings::{
    SECRET_CHAT_LAUNCH_FAILED, SECRET_CHAT_LIMIT_REACHED, SECRET_CHAT_NOT_FOUND,
    SECRET_CHAT_RECORDING_FAILED, SECRET_PUSH_APPROVAL_TITLE, SECRET_PUSH_INPUT_TITLE,
};
use crate::hosted_runtime::HostedRuntime;
use crate::local_routes::live_changes::LiveChanges;
use crate::strings::PUSH_REVIEW_BODY;
use crate::web_push::WebPushService;
use crate::{ApiError, DetailedError};

const SECRET_CHAT_LIMIT: usize = 8;
const SECRET_CHAT_LIFETIME: Duration = Duration::from_secs(90);

#[derive(Clone)]
pub(crate) struct SecretChats {
    inner: Arc<Inner>,
}

struct Inner {
    runtime: HostedRuntime,
    web_push: Option<WebPushService>,
    slots: Arc<Semaphore>,
    sessions: Mutex<BTreeMap<Uuid, Chat>>,
    live: LiveChanges,
    lifetime: Duration,
}

struct Chat {
    owner: String,
    session: LiveSession,
    store: LocalEventStore,
    _slot: OwnedSemaphorePermit,
    _expiry: oneshot::Sender<()>,
    closed: watch::Sender<bool>,
    expires_at_ms: i64,
}

impl Chat {
    async fn stop(self) {
        self.closed.send_replace(true);
        self.session.stop().await;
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
        let lifetime = std::env::var("ACPC_SECRET_CHAT_LIFETIME_MS")
            .ok()
            .and_then(|value| value.parse::<u64>().ok())
            .filter(|milliseconds| *milliseconds > 0)
            .map_or(SECRET_CHAT_LIFETIME, Duration::from_millis);
        Self {
            inner: Arc::new(Inner {
                runtime,
                web_push,
                slots: Arc::new(Semaphore::new(SECRET_CHAT_LIMIT)),
                sessions: Mutex::new(BTreeMap::new()),
                live: LiveChanges::default(),
                lifetime,
            }),
        }
    }

    pub(super) async fn create(&self, owner: String) -> Result<Uuid, DetailedError> {
        let slot = Arc::clone(&self.inner.slots)
            .try_acquire_owned()
            .map_err(|_| ApiError(StatusCode::CONFLICT, SECRET_CHAT_LIMIT_REACHED))?;
        let id = Uuid::new_v4();
        let store = LocalEventStore::open_ephemeral().await.map_err(|_| {
            ApiError(
                StatusCode::INTERNAL_SERVER_ERROR,
                SECRET_CHAT_RECORDING_FAILED,
            )
        })?;
        let session = self
            .inner
            .runtime
            .start_secret_chat()
            .await
            .map_err(|error| {
                DetailedError::because(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    SECRET_CHAT_LAUNCH_FAILED,
                    error,
                )
            })?;
        let binding = Event::HarnessBound {
            harness_id: "hosted".to_owned(),
            native_session_id: session.native_id.clone(),
            cwd: Some("/workspace".to_owned()),
            model_id: session.controls().current_model.clone(),
        };
        let recorded = async {
            store.create(id, "/workspace").await?;
            store.append(id, binding).await?;
            Ok::<(), anyhow::Error>(())
        }
        .await;
        if recorded.is_err() {
            session.shutdown().await;
            return Err(ApiError(
                StatusCode::INTERNAL_SERVER_ERROR,
                SECRET_CHAT_RECORDING_FAILED,
            )
            .into());
        }
        let session = LiveSession::start_ephemeral(session, store.clone(), id);
        let (expiry, expiry_closed) = oneshot::channel();
        let (closed, closed_rx) = watch::channel(false);
        spawn_push_watcher(
            store.clone(),
            id,
            self.inner.web_push.clone(),
            owner.clone(),
            self.inner.live.clone(),
            closed_rx,
        );
        let owner_key = owner.clone();
        let lifetime = self.inner.lifetime;
        let chat = Chat {
            owner,
            session,
            store,
            _slot: slot,
            _expiry: expiry,
            closed,
            expires_at_ms: now_ms() + lifetime.as_millis() as i64,
        };
        self.inner.sessions.lock().await.insert(id, chat);
        self.notify_live(&owner_key);
        let inner = Arc::downgrade(&self.inner);
        tokio::spawn(async move {
            tokio::select! {
                _ = expiry_closed => return,
                _ = tokio::time::sleep(lifetime) => {}
            }
            let Some(inner) = Weak::upgrade(&inner) else {
                return;
            };
            let entry = inner.sessions.lock().await.remove(&id);
            if let Some(entry) = entry {
                let owner = entry.owner.clone();
                entry.stop().await;
                inner.live.notify(&owner);
            }
        });
        Ok(id)
    }

    pub(crate) async fn stop_all(&self) {
        let sessions = std::mem::take(&mut *self.inner.sessions.lock().await);
        futures_util::future::join_all(
            sessions
                .into_values()
                .map(|session| async move { session.stop().await }),
        )
        .await;
    }

    pub(super) async fn find(
        &self,
        id: Uuid,
        owner: &str,
    ) -> Result<(LiveSession, LocalEventStore), ApiError> {
        let sessions = self.inner.sessions.lock().await;
        let Some(chat) = sessions
            .get(&id)
            .filter(|chat| chat.owner.as_str() == owner)
        else {
            return Err(ApiError(StatusCode::NOT_FOUND, SECRET_CHAT_NOT_FOUND));
        };
        Ok((chat.session.clone(), chat.store.clone()))
    }

    pub(super) async fn stream_store(
        &self,
        id: Uuid,
        owner: &str,
    ) -> Result<(LocalEventStore, watch::Receiver<bool>), ApiError> {
        let sessions = self.inner.sessions.lock().await;
        let Some(chat) = sessions
            .get(&id)
            .filter(|chat| chat.owner.as_str() == owner)
        else {
            return Err(ApiError(StatusCode::NOT_FOUND, SECRET_CHAT_NOT_FOUND));
        };
        Ok((chat.store.clone(), chat.closed.subscribe()))
    }

    pub(crate) async fn expires_at(&self, id: Uuid, owner: &str) -> Result<i64, ApiError> {
        let sessions = self.inner.sessions.lock().await;
        sessions
            .get(&id)
            .filter(|chat| chat.owner.as_str() == owner)
            .map(|chat| chat.expires_at_ms)
            .ok_or(ApiError(StatusCode::NOT_FOUND, SECRET_CHAT_NOT_FOUND))
    }

    pub(crate) async fn attention(&self, owner: &str) -> Vec<serde_json::Value> {
        let entries = {
            let sessions = self.inner.sessions.lock().await;
            sessions
                .iter()
                .filter(|(_, chat)| chat.owner.as_str() == owner)
                .map(|(id, chat)| (*id, chat.session.clone(), chat.expires_at_ms))
                .collect::<Vec<_>>()
        };
        let mut output = Vec::new();
        for (id, session, expires_at_ms) in entries {
            for card in session.broker().cards().await {
                let mut item = match card {
                    BrokerCard::Permission(card) => serde_json::json!({
                        "decision_id": card.decision_id,
                        "type": "permission",
                        "origin": card.origin,
                    }),
                    BrokerCard::Form(view) => serde_json::json!({
                        "decision_id": view.card.decision_id,
                        "type": "form",
                    }),
                };
                if let Some(map) = item.as_object_mut() {
                    map.insert("kind".to_owned(), serde_json::json!("secret"));
                    map.insert("id".to_owned(), serde_json::json!(id));
                    map.insert("expires_at_ms".to_owned(), serde_json::json!(expires_at_ms));
                }
                output.push(item);
            }
        }
        output
    }

    pub(super) async fn close(&self, id: Uuid, owner: &str) -> Result<(), ApiError> {
        let entry = {
            let mut sessions = self.inner.sessions.lock().await;
            if sessions
                .get(&id)
                .is_some_and(|chat| chat.owner.as_str() == owner)
            {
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

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_millis() as i64)
}

fn spawn_push_watcher(
    store: LocalEventStore,
    id: Uuid,
    push: Option<WebPushService>,
    owner: String,
    live: LiveChanges,
    closed: watch::Receiver<bool>,
) {
    tokio::spawn(async move {
        let Ok(mut subscription) = store.subscribe(id, 0).await else {
            return;
        };
        let mut closed_watch = closed;
        loop {
            tokio::select! {
                batch = subscription.next_batch() => {
                    let Ok(batch) = batch else {
                        break;
                    };
                    for item in batch.iter() {
                        if matches!(item.event, Event::PermissionRequested { .. } | Event::ElicitationRequested { .. } | Event::PermissionResolved { .. } | Event::PermissionWithdrawn { .. } | Event::ElicitationResolved { .. }) {
                            live.notify(&owner);
                        }
                        let Some(push) = &push else {
                            continue;
                        };
                        match &item.event {
                            Event::PermissionRequested { card } => {
                                push.notify_owner(
                                    &owner,
                                    t!(SECRET_PUSH_APPROVAL_TITLE).into_owned(),
                                    t!(PUSH_REVIEW_BODY).into_owned(),
                                    format!("acpc-decision-{}", card.decision_id),
                                );
                            }
                            Event::ElicitationRequested { card } => {
                                push.notify_owner(
                                    &owner,
                                    t!(SECRET_PUSH_INPUT_TITLE).into_owned(),
                                    t!(PUSH_REVIEW_BODY).into_owned(),
                                    format!("acpc-decision-{}", card.decision_id),
                                );
                            }
                            _ => {}
                        }
                    }
                }
                _ = closed_watch.changed() => {
                    if *closed_watch.borrow() {
                        break;
                    }
                }
            }
        }
    });
}
