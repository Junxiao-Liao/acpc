use std::path::PathBuf;
use std::sync::Arc;

use acpc_protocol::capabilities::SessionControls;
use tokio::sync::{Mutex, Notify, RwLock, mpsc, oneshot};
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::approvals::DecisionBroker;
use crate::live_session::driver;
use crate::live_session::switch_request::{ModelRequest, SwitchRequest};
use crate::local_events::{LocalEventStore, SessionLease};
use crate::registry::Registry;
use crate::session::Session;
use crate::turn_queue::TurnQueue;

pub(crate) struct Admission {
    pub closed: bool,
    pub switching: bool,
}

pub(crate) struct Shared {
    pub admission: Arc<Mutex<Admission>>,
    pub notify: Arc<Notify>,
    pub cancellation: CancellationToken,
    pub controls: Arc<RwLock<SessionControls>>,
}

struct Inner {
    queue: TurnQueue,
    broker: DecisionBroker,
    shared: Shared,
    driver: Mutex<Option<JoinHandle<()>>>,
    switch_requests: Option<mpsc::Sender<SwitchRequest>>,
    model_requests: mpsc::Sender<ModelRequest>,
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
    pub fn start(
        session: Session,
        store: LocalEventStore,
        id: Uuid,
        lease: SessionLease,
        local_cwd: PathBuf,
    ) -> Self {
        Self::start_driver(session, store, id, Some(lease), Some(local_cwd))
    }

    pub fn start_ephemeral(session: Session, store: LocalEventStore, id: Uuid) -> Self {
        Self::start_driver(session, store, id, None, None)
    }

    fn start_driver(
        session: Session,
        store: LocalEventStore,
        id: Uuid,
        lease: Option<SessionLease>,
        local_cwd: Option<PathBuf>,
    ) -> Self {
        let queue = TurnQueue::new(store.clone(), id);
        let broker = DecisionBroker::new(store.clone(), id);
        let controls = Arc::new(RwLock::new(session.controls().clone()));
        let shared = Shared {
            admission: Arc::new(Mutex::new(Admission {
                closed: false,
                switching: false,
            })),
            notify: Arc::new(Notify::new()),
            cancellation: CancellationToken::new(),
            controls: Arc::clone(&controls),
        };
        let driver_shared = Shared {
            admission: Arc::clone(&shared.admission),
            notify: Arc::clone(&shared.notify),
            cancellation: shared.cancellation.clone(),
            controls,
        };
        let driver_queue = queue.clone();
        let driver_broker = broker.clone();
        let local = lease.is_some();
        let (switch_requests, switches) = mpsc::channel(1);
        let (model_requests, models) = mpsc::channel(4);
        let driver_task = tokio::spawn(async move {
            driver::run(
                session,
                driver::DriverInput {
                    store,
                    logical_session_id: id,
                    local_cwd,
                    queue: driver_queue,
                    broker: driver_broker,
                    shared: driver_shared,
                    switches,
                    models,
                },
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
                switch_requests: local.then_some(switch_requests),
                model_requests,
            }),
        }
    }

    pub async fn submit(&self, text: String) -> anyhow::Result<Uuid> {
        let mut admission = self.inner.shared.admission.lock().await;
        if self.inner.shared.cancellation.is_cancelled() || self.driver_finished().await {
            admission.closed = true;
            self.inner.shared.cancellation.cancel();
        }
        anyhow::ensure!(
            !admission.closed && !admission.switching,
            "session cannot accept prompts"
        );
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
        if admission.closed || admission.switching {
            return Ok(false);
        }
        let result = self.inner.queue.cancel_active(id).await;
        drop(admission);
        result
    }

    pub async fn switch_local_harness(
        &self,
        registry: Arc<Registry>,
        cwd: PathBuf,
        target: String,
    ) -> anyhow::Result<()> {
        let requests = self
            .inner
            .switch_requests
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("session is not local"))?;
        let (reply, outcome) = oneshot::channel();
        {
            let mut admission = self.inner.shared.admission.lock().await;
            anyhow::ensure!(
                !admission.closed
                    && !admission.switching
                    && !self.inner.shared.cancellation.is_cancelled()
                    && !self.driver_finished().await,
                "session cannot switch harnesses"
            );
            anyhow::ensure!(
                self.inner.queue.is_idle().await,
                "session has active or queued prompts"
            );
            requests
                .try_send(SwitchRequest {
                    registry,
                    cwd,
                    target,
                    reply,
                })
                .map_err(|_| anyhow::anyhow!("session cannot switch harnesses"))?;
            admission.switching = true;
        }
        outcome
            .await
            .map_err(|_| anyhow::anyhow!("session closed during switch"))?
    }

    pub fn broker(&self) -> &DecisionBroker {
        &self.inner.broker
    }

    pub async fn controls(&self) -> SessionControls {
        self.inner.shared.controls.read().await.clone()
    }

    pub async fn set_model(&self, model_id: String) -> anyhow::Result<()> {
        let (reply, outcome) = oneshot::channel();
        {
            let admission = self.inner.shared.admission.lock().await;
            anyhow::ensure!(
                !admission.closed
                    && !admission.switching
                    && !self.inner.shared.cancellation.is_cancelled()
                    && !self.driver_finished().await,
                "session cannot change model"
            );
            anyhow::ensure!(
                self.inner.queue.is_idle().await,
                "session has active or queued prompts"
            );
            self.inner
                .model_requests
                .try_send(ModelRequest { model_id, reply })
                .map_err(|_| anyhow::anyhow!("session cannot change model"))?;
        }
        outcome
            .await
            .map_err(|_| anyhow::anyhow!("session closed during model update"))?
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
