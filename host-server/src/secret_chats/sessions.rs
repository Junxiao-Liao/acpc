use std::collections::BTreeMap;
use std::sync::{Arc, Weak};
use std::time::Duration;

use acpc_core::{LiveSession, LocalEventStore};
use acpc_protocol::events::Event;
use axum::http::StatusCode;
use tokio::sync::{Mutex, OwnedSemaphorePermit, Semaphore, oneshot, watch};
use uuid::Uuid;

use crate::ApiError;
use crate::hosted_runtime::HostedRuntime;

const SECRET_CHAT_LIMIT: usize = 8;
const SECRET_CHAT_LIFETIME: Duration = Duration::from_secs(90);

#[derive(Clone)]
pub(crate) struct SecretChats {
    inner: Arc<Inner>,
}

struct Inner {
    runtime: HostedRuntime,
    slots: Arc<Semaphore>,
    sessions: Mutex<BTreeMap<Uuid, Chat>>,
}

struct Chat {
    owner: String,
    session: LiveSession,
    store: LocalEventStore,
    _slot: OwnedSemaphorePermit,
    _expiry: oneshot::Sender<()>,
    closed: watch::Sender<bool>,
}

impl Chat {
    async fn stop(self) {
        self.closed.send_replace(true);
        self.session.stop().await;
    }
}

impl SecretChats {
    #[cfg(feature = "cloud-catalog")]
    pub(crate) fn runtime(&self) -> HostedRuntime {
        self.inner.runtime.clone()
    }

    pub(crate) fn new(runtime: HostedRuntime) -> Self {
        Self {
            inner: Arc::new(Inner {
                runtime,
                slots: Arc::new(Semaphore::new(SECRET_CHAT_LIMIT)),
                sessions: Mutex::new(BTreeMap::new()),
            }),
        }
    }

    pub(super) async fn create(&self, owner: String) -> Result<Uuid, ApiError> {
        let slot = Arc::clone(&self.inner.slots)
            .try_acquire_owned()
            .map_err(|_| ApiError(StatusCode::CONFLICT, "secret chat limit reached"))?;
        let id = Uuid::new_v4();
        let store = LocalEventStore::open_ephemeral().await.map_err(|_| {
            ApiError(
                StatusCode::INTERNAL_SERVER_ERROR,
                "secret chat recording failed",
            )
        })?;
        let session = self.inner.runtime.start_secret_chat().await.map_err(|_| {
            ApiError(
                StatusCode::INTERNAL_SERVER_ERROR,
                "secret chat launch failed",
            )
        })?;
        let binding = Event::HarnessBound {
            harness_id: "hosted".to_owned(),
            native_session_id: session.native_id.clone(),
            cwd: Some("/workspace".to_owned()),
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
                "secret chat recording failed",
            ));
        }
        let session = LiveSession::start_ephemeral(session, store.clone(), id);
        let (expiry, expiry_closed) = oneshot::channel();
        let (closed, _) = watch::channel(false);
        let chat = Chat {
            owner,
            session,
            store,
            _slot: slot,
            _expiry: expiry,
            closed,
        };
        self.inner.sessions.lock().await.insert(id, chat);
        let inner = Arc::downgrade(&self.inner);
        tokio::spawn(async move {
            tokio::select! {
                _ = expiry_closed => return,
                _ = tokio::time::sleep(SECRET_CHAT_LIFETIME) => {}
            }
            let Some(inner) = Weak::upgrade(&inner) else {
                return;
            };
            let entry = inner.sessions.lock().await.remove(&id);
            if let Some(entry) = entry {
                entry.stop().await;
            }
        });
        Ok(id)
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
            return Err(ApiError(StatusCode::NOT_FOUND, "secret chat not found"));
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
            return Err(ApiError(StatusCode::NOT_FOUND, "secret chat not found"));
        };
        Ok((chat.store.clone(), chat.closed.subscribe()))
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
            return Err(ApiError(StatusCode::NOT_FOUND, "secret chat not found"));
        };
        entry.stop().await;
        Ok(())
    }
}
