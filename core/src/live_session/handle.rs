use std::sync::Arc;

use tokio::sync::{Mutex, Notify};
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::approvals::DecisionBroker;
use crate::live_session::driver;
use crate::local_events::{LocalEventStore, SessionLease};
use crate::session::Session;
use crate::turn_queue::TurnQueue;

pub(crate) struct Admission {
    pub closed: bool,
}

pub(crate) struct Shared {
    pub admission: Arc<Mutex<Admission>>,
    pub notify: Arc<Notify>,
    pub cancellation: CancellationToken,
}

struct Inner {
    queue: TurnQueue,
    broker: DecisionBroker,
    shared: Shared,
    driver: Mutex<Option<JoinHandle<()>>>,
}

impl Drop for Inner {
    fn drop(&mut self) {
        self.shared.cancellation.cancel();
    }
}

#[derive(Clone)]
pub struct LiveSession {
    inner: Arc<Inner>,
}

impl LiveSession {
    pub fn start(session: Session, store: LocalEventStore, id: Uuid, lease: SessionLease) -> Self {
        Self::start_driver(session, store, id, Some(lease))
    }

    pub fn start_ephemeral(session: Session, store: LocalEventStore, id: Uuid) -> Self {
        Self::start_driver(session, store, id, None)
    }

    fn start_driver(
        session: Session,
        store: LocalEventStore,
        id: Uuid,
        lease: Option<SessionLease>,
    ) -> Self {
        let queue = TurnQueue::new(store.clone(), id);
        let broker = DecisionBroker::new(store.clone(), id);
        let shared = Shared {
            admission: Arc::new(Mutex::new(Admission { closed: false })),
            notify: Arc::new(Notify::new()),
            cancellation: CancellationToken::new(),
        };
        let driver_shared = Shared {
            admission: Arc::clone(&shared.admission),
            notify: Arc::clone(&shared.notify),
            cancellation: shared.cancellation.clone(),
        };
        let driver_queue = queue.clone();
        let driver_broker = broker.clone();
        let driver_task = tokio::spawn(async move {
            driver::run(
                session,
                store,
                id,
                driver_queue,
                driver_broker,
                driver_shared,
            )
            .await;
            drop(lease);
        });
        Self {
            inner: Arc::new(Inner {
                queue,
                broker,
                shared,
                driver: Mutex::new(Some(driver_task)),
            }),
        }
    }

    pub async fn submit(&self, text: String) -> anyhow::Result<Uuid> {
        let mut admission = self.inner.shared.admission.lock().await;
        if self.inner.shared.cancellation.is_cancelled() || self.driver_finished().await {
            admission.closed = true;
            self.inner.shared.cancellation.cancel();
        }
        anyhow::ensure!(!admission.closed, "session is closed");
        let id = self.inner.queue.submit(text).await?;
        drop(admission);
        self.inner.shared.notify.notify_one();
        Ok(id)
    }

    pub async fn cancel(&self, id: Uuid) -> anyhow::Result<bool> {
        let mut admission = self.inner.shared.admission.lock().await;
        if self.inner.shared.cancellation.is_cancelled() || self.driver_finished().await {
            admission.closed = true;
            self.inner.shared.cancellation.cancel();
        }
        if admission.closed {
            return Ok(false);
        }
        let result = self.inner.queue.cancel_active(id).await;
        drop(admission);
        result
    }

    pub fn broker(&self) -> &DecisionBroker {
        &self.inner.broker
    }

    async fn driver_finished(&self) -> bool {
        let driver = self.inner.driver.lock().await;
        driver.as_ref().is_none_or(|driver| driver.is_finished())
    }

    pub async fn stop(&self) {
        {
            let mut admission = self.inner.shared.admission.lock().await;
            admission.closed = true;
        }
        self.inner.shared.cancellation.cancel();
        let mut driver_task = self.inner.driver.lock().await;
        let driver = driver_task.take();
        drop(driver_task);
        if let Some(driver) = driver {
            let _ = driver.await;
        }
    }
}
