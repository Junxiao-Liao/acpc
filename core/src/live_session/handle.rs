use std::path::PathBuf;
use std::sync::Arc;

use acpc_protocol::capabilities::SessionControls;
use acpc_protocol::orchestration::Tier;
use rust_i18n::t;
use tokio::sync::{Mutex, Notify, RwLock, mpsc, oneshot};
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::strings::{
    ACTION_MODE, ACTION_MODEL, ACTION_THOUGHT_LEVEL, MODE_ID_EMPTY, SESSION_ACTIVE_OR_QUEUED,
    SESSION_CANNOT_ACCEPT_PROMPTS, SESSION_CANNOT_CHANGE_ACTION, SESSION_CANNOT_SWITCH,
    SESSION_CLOSED_DURING_ACTION_UPDATE, SESSION_CLOSED_DURING_SWITCH, SESSION_NOT_LOCAL,
};
use crate::approvals::DecisionBroker;
use crate::live_session::driver::{self, OrchestrationOverride};
use crate::live_session::switch_request::{
    ModelConfigRequest, ModelConfigRequestKind, SwitchRequest,
};
use crate::local_events::{LocalEventStore, SessionLease};
use crate::registry::{ActiveOrchestration, Registry, TierCandidate};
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
    pub desired_mode: Arc<Mutex<Option<String>>>,
    pub desired_mode_pending: Arc<Mutex<bool>>,
    pub failure: Arc<Mutex<Option<String>>>,
}

struct Inner {
    queue: TurnQueue,
    broker: DecisionBroker,
    shared: Shared,
    driver: Mutex<Option<JoinHandle<()>>>,
    switch_requests: Option<mpsc::Sender<SwitchRequest>>,
    model_config_requests: mpsc::Sender<ModelConfigRequest>,
    orchestration_override: Arc<Mutex<OrchestrationOverride>>,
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
        Self::start_local(session, store, id, lease, local_cwd)
    }

    pub fn start_local(
        session: Session,
        store: LocalEventStore,
        id: Uuid,
        lease: SessionLease,
        local_cwd: PathBuf,
    ) -> Self {
        Self::start_local_with_policy(session, store, id, lease, local_cwd, None)
    }

    pub fn start_local_with_policy(
        session: Session,
        store: LocalEventStore,
        id: Uuid,
        lease: SessionLease,
        local_cwd: PathBuf,
        orchestration_override: Option<ActiveOrchestration>,
    ) -> Self {
        Self::start_driver(
            session,
            store,
            id,
            Some(lease),
            Some(local_cwd),
            match orchestration_override {
                Some(active) => OrchestrationOverride::Override(Some(active)),
                None => OrchestrationOverride::Inherit,
            },
        )
    }

    pub fn start_local_with_launch_policy(
        session: Session,
        store: LocalEventStore,
        id: Uuid,
        lease: SessionLease,
        local_cwd: PathBuf,
        orchestration_override: Option<ActiveOrchestration>,
    ) -> Self {
        Self::start_driver(
            session,
            store,
            id,
            Some(lease),
            Some(local_cwd),
            OrchestrationOverride::Override(orchestration_override),
        )
    }

    pub fn start_ephemeral(session: Session, store: LocalEventStore, id: Uuid) -> Self {
        Self::start_driver(
            session,
            store,
            id,
            None,
            None,
            OrchestrationOverride::Inherit,
        )
    }

    fn start_driver(
        session: Session,
        store: LocalEventStore,
        id: Uuid,
        lease: Option<SessionLease>,
        local_cwd: Option<PathBuf>,
        orchestration_override: OrchestrationOverride,
    ) -> Self {
        let queue = TurnQueue::new(store.clone(), id);
        let broker = DecisionBroker::new(store.clone(), id);
        let controls = Arc::new(RwLock::new(session.controls().clone()));
        let initial_mode = session.approval_policy().map(str::to_owned).or_else(|| {
            session
                .controls()
                .mode_option()
                .and_then(|option| option.current_value_str().map(str::to_owned))
        });
        let desired_mode = Arc::new(Mutex::new(initial_mode));
        let desired_mode_pending = Arc::new(Mutex::new(false));
        let failure = Arc::new(Mutex::new(None));
        let orchestration_override = Arc::new(Mutex::new(orchestration_override));
        let shared = Shared {
            admission: Arc::new(Mutex::new(Admission {
                closed: false,
                switching: false,
            })),
            notify: Arc::new(Notify::new()),
            cancellation: CancellationToken::new(),
            controls: Arc::clone(&controls),
            desired_mode: Arc::clone(&desired_mode),
            desired_mode_pending: Arc::clone(&desired_mode_pending),
            failure: Arc::clone(&failure),
        };
        let driver_shared = Shared {
            admission: Arc::clone(&shared.admission),
            notify: Arc::clone(&shared.notify),
            cancellation: shared.cancellation.clone(),
            controls,
            desired_mode,
            desired_mode_pending,
            failure,
        };
        let driver_queue = queue.clone();
        let driver_broker = broker.clone();
        let driver_failure = Arc::clone(&driver_shared.failure);
        let driver_override = Arc::clone(&orchestration_override);
        let local = lease.is_some();
        let (switch_requests, switches) = mpsc::channel(1);
        let (model_config_requests, model_configs) = mpsc::channel(4);
        if lease.is_none() {
            store.mark_ephemeral_owner(id);
        }
        let driver_store = store.clone();
        let driver_task = tokio::spawn(Box::pin(async move {
            let result = Box::pin(driver::run(
                session,
                driver::DriverInput {
                    store,
                    logical_session_id: id,
                    local_cwd,
                    queue: driver_queue,
                    broker: driver_broker,
                    shared: driver_shared,
                    switches,
                    model_configs,
                    orchestration_override: driver_override,
                },
            ))
            .await;
            if let Err(error) = result {
                *driver_failure.lock().await = Some(error.to_string());
            }
            drop(lease);
            if !local {
                driver_store.unmark_ephemeral_owner(id);
            }
        }));
        Self {
            inner: Arc::new(Inner {
                queue,
                broker,
                shared,
                driver: Mutex::new(Some(driver_task)),
                switch_requests: local.then_some(switch_requests),
                model_config_requests,
                orchestration_override,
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
            t!(SESSION_CANNOT_ACCEPT_PROMPTS).to_string()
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
            .ok_or_else(|| anyhow::anyhow!(t!(SESSION_NOT_LOCAL).to_string()))?;
        let (reply, outcome) = oneshot::channel();
        {
            let mut admission = self.inner.shared.admission.lock().await;
            anyhow::ensure!(
                !admission.closed
                    && !admission.switching
                    && !self.inner.shared.cancellation.is_cancelled()
                    && !self.driver_finished().await,
                t!(SESSION_CANNOT_SWITCH).to_string()
            );
            anyhow::ensure!(
                self.inner.queue.is_idle().await,
                t!(SESSION_ACTIVE_OR_QUEUED).to_string()
            );
            requests
                .try_send(SwitchRequest {
                    registry,
                    cwd,
                    target,
                    reply,
                })
                .map_err(|_| anyhow::anyhow!(t!(SESSION_CANNOT_SWITCH).to_string()))?;
            admission.switching = true;
        }
        outcome
            .await
            .map_err(|_| anyhow::anyhow!(t!(SESSION_CLOSED_DURING_SWITCH).to_string()))?
    }

    pub async fn is_idle(&self) -> bool {
        self.inner.queue.is_idle().await
    }

    pub fn broker(&self) -> &DecisionBroker {
        &self.inner.broker
    }

    pub async fn controls(&self) -> SessionControls {
        self.inner.shared.controls.read().await.clone()
    }

    pub async fn set_model(&self, model_id: String) -> anyhow::Result<()> {
        self.send_model_request(
            ModelConfigRequestKind::SelectModel(model_id),
            t!(ACTION_MODEL).to_string(),
        )
        .await
    }

    pub async fn set_thought_level(&self, level: String) -> anyhow::Result<()> {
        self.send_model_request(
            ModelConfigRequestKind::SetThoughtLevel(level),
            t!(ACTION_THOUGHT_LEVEL).to_string(),
        )
        .await
    }

    pub async fn initialize_mode(&self, mode_id: String) {
        let mode_id = mode_id.trim().to_owned();
        if mode_id.is_empty() {
            return;
        }
        let policy = self
            .inner
            .shared
            .controls
            .read()
            .await
            .classify_mode(&mode_id);
        self.inner.broker.set_native_auto(
            self.inner
                .shared
                .controls
                .read()
                .await
                .supports_native_auto_mode(),
        );
        self.inner.broker.set_policy(policy).await;
        *self.inner.shared.desired_mode.lock().await = Some(mode_id);
        *self.inner.shared.desired_mode_pending.lock().await = false;
    }

    pub async fn set_mode(&self, mode_id: String) -> anyhow::Result<()> {
        let mode_id = mode_id.trim().to_owned();
        anyhow::ensure!(!mode_id.is_empty(), t!(MODE_ID_EMPTY).to_string());
        if self.inner.queue.is_idle().await {
            match self
                .send_model_request(
                    ModelConfigRequestKind::SetMode(mode_id.clone()),
                    t!(ACTION_MODE).to_string(),
                )
                .await
            {
                Ok(()) => return Ok(()),
                Err(error)
                    if error
                        .to_string()
                        .contains("session has active or queued prompts") => {}
                Err(error) => return Err(error),
            }
        }
        let policy = self
            .inner
            .shared
            .controls
            .read()
            .await
            .classify_mode(&mode_id);
        self.inner.broker.set_native_auto(
            self.inner
                .shared
                .controls
                .read()
                .await
                .supports_native_auto_mode(),
        );
        self.inner.broker.set_policy(policy).await;
        *self.inner.shared.desired_mode.lock().await = Some(mode_id);
        *self.inner.shared.desired_mode_pending.lock().await = true;
        Ok(())
    }

    pub async fn active_mode(&self) -> Option<String> {
        if !self.inner.queue.is_idle().await
            && let Some(desired) = self.inner.shared.desired_mode.lock().await.clone()
        {
            return Some(desired);
        }
        self.inner
            .shared
            .desired_mode
            .lock()
            .await
            .clone()
            .or_else(|| {
                self.inner
                    .shared
                    .controls
                    .try_read()
                    .ok()
                    .and_then(|controls| {
                        controls
                            .mode_option()
                            .and_then(|option| option.current_value_str().map(str::to_owned))
                    })
            })
    }

    async fn send_model_request(
        &self,
        kind: ModelConfigRequestKind,
        action: String,
    ) -> anyhow::Result<()> {
        let (reply, outcome) = oneshot::channel();
        {
            let mut admission = self.inner.shared.admission.lock().await;
            anyhow::ensure!(
                !admission.closed
                    && !admission.switching
                    && !self.inner.shared.cancellation.is_cancelled()
                    && !self.driver_finished().await,
                t!(SESSION_CANNOT_CHANGE_ACTION, action = action.as_str()).to_string()
            );
            anyhow::ensure!(
                self.inner.queue.is_idle().await,
                t!(SESSION_ACTIVE_OR_QUEUED).to_string()
            );
            admission.switching = true;
            if self
                .inner
                .model_config_requests
                .try_send(ModelConfigRequest { kind, reply })
                .is_err()
            {
                admission.switching = false;
                anyhow::bail!(
                    t!(SESSION_CANNOT_CHANGE_ACTION, action = action.as_str()).to_string()
                );
            }
        }
        outcome.await.map_err(|_| {
            anyhow::anyhow!(
                t!(
                    SESSION_CLOSED_DURING_ACTION_UPDATE,
                    action = action.as_str()
                )
                .to_string()
            )
        })?
    }

    pub async fn clear_orchestration_override(&self) {
        *self.inner.orchestration_override.lock().await = OrchestrationOverride::Inherit;
    }

    pub async fn set_orchestration_override(&self, active: Option<ActiveOrchestration>) {
        *self.inner.orchestration_override.lock().await = OrchestrationOverride::Override(active);
    }

    pub async fn replace_overridden_candidate(&self, tier: Tier, candidate: TierCandidate) {
        if let OrchestrationOverride::Override(Some(active)) =
            &mut *self.inner.orchestration_override.lock().await
        {
            active.replace_sole_candidate(tier, candidate);
        }
    }

    pub async fn driver_error(&self) -> Option<String> {
        self.inner.shared.failure.lock().await.clone()
    }

    pub async fn is_finished(&self) -> bool {
        self.driver_finished().await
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
