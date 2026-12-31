#![expect(
    clippy::await_holding_invalid_type,
    reason = "a prompt or change is admitted as a whole, so closing the session waits for it"
)]

use std::path::PathBuf;
use std::sync::Arc;

use acpc_protocol::capabilities::SessionControls;
use acpc_protocol::orchestration::{ResearchRequest, Tier};
use rust_i18n::t;
use tokio::sync::{Mutex, MutexGuard, Notify, RwLock, mpsc, watch};
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::admission::{Admission, DesiredMode, Shared};
use super::strings::{RESEARCH_NEEDS_LOCAL_SESSION, SESSION_CANNOT_ACCEPT_PROMPTS};
use crate::approvals::DecisionBroker;
use crate::live_session::driver::{self, OrchestrationOverride};
use crate::live_session::switch_request::{ModelConfigRequest, SwitchRequest};
use crate::local_events::{LocalEventStore, SessionLease, WAIT_AT_THE_END};
use crate::orchestration::AgentsElsewhere;
use crate::orchestration::boards::{Boards, is_swarm_command, swarm_task};
use crate::registry::{ActiveOrchestration, TierCandidate};
use crate::session::Session;
use crate::turn_queue::TurnQueue;

pub(super) struct Inner {
    pub(super) store: LocalEventStore,
    pub(super) logical_session_id: Uuid,
    pub(super) queue: TurnQueue,
    pub(super) broker: DecisionBroker,
    pub(super) shared: Shared,
    driver: Mutex<Option<JoinHandle<()>>>,
    pub(super) switch_requests: Option<mpsc::Sender<SwitchRequest>>,
    pub(super) model_config_requests: mpsc::Sender<ModelConfigRequest>,
    orchestration_override: Arc<Mutex<OrchestrationOverride>>,
    may_research: bool,
    runs_workers: bool,
    pub(super) boards: Boards,
}

impl Drop for Inner {
    fn drop(&mut self) {
        self.shared.cancellation.cancel();
    }
}

#[derive(Clone)]
pub struct LiveSession {
    pub(super) inner: Arc<Inner>,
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
            (
                match orchestration_override {
                    Some(active) => OrchestrationOverride::Override(Some(active)),
                    None => OrchestrationOverride::Inherit,
                },
                None,
            ),
        )
    }

    pub fn start_ephemeral(
        session: Session,
        store: LocalEventStore,
        id: Uuid,
        elsewhere: AgentsElsewhere,
    ) -> Self {
        Self::start_driver(
            session,
            store,
            id,
            None,
            None,
            (OrchestrationOverride::Inherit, Some(elsewhere)),
        )
    }

    fn start_driver(
        mut session: Session,
        store: LocalEventStore,
        id: Uuid,
        lease: Option<SessionLease>,
        local_cwd: Option<PathBuf>,
        (orchestration_override, elsewhere): (OrchestrationOverride, Option<AgentsElsewhere>),
    ) -> Self {
        session.peer.log_fields.session_id = Some(id.to_string());
        let runs_workers = local_cwd.is_some();
        let may_research = runs_workers || elsewhere.is_some();
        let queue = TurnQueue::new(store.clone(), id);
        let broker = DecisionBroker::with_policy(store.clone(), id, session.decision_policy());
        broker.set_native_auto(session.controls().supports_native_auto_mode());
        let orchestration_override = Arc::new(Mutex::new(orchestration_override));
        let shared = Shared {
            admission: Arc::default(),
            notify: Arc::new(Notify::new()),
            cancellation: CancellationToken::new(),
            controls: Arc::new(RwLock::new(session.controls().clone())),
            desired_mode: Arc::new(Mutex::new(DesiredMode {
                mode: session.mode_in_effect().map(str::to_owned),
                pending: false,
            })),
            failure: watch::Sender::new(None),
        };
        let driver_shared = shared.clone();
        let driver_queue = queue.clone();
        let driver_broker = broker.clone();
        let driver_failure = driver_shared.failure.clone();
        let boards = Boards::new(store.clone(), &id.to_string());
        let driver_boards = boards.clone();
        let driver_override = Arc::clone(&orchestration_override);
        let local = lease.is_some();
        let (switch_requests, switches) = mpsc::channel(1);
        let (model_config_requests, model_configs) = mpsc::channel(4);
        if lease.is_none() {
            store.mark_ephemeral_owner(id);
        }
        let driver_store = store.clone();
        let handle_store = store.clone();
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
                    elsewhere,
                    boards: driver_boards,
                },
            ))
            .await;
            if let Err(error) = result {
                driver_failure.send_replace(Some(error.to_string()));
            }
            drop(lease);
            if !local {
                driver_store.unmark_ephemeral_owner(id);
            }
        }));
        Self {
            inner: Arc::new(Inner {
                store: handle_store,
                logical_session_id: id,
                queue,
                broker,
                shared,
                driver: Mutex::new(Some(driver_task)),
                switch_requests: local.then_some(switch_requests),
                model_config_requests,
                orchestration_override,
                may_research,
                runs_workers,
                boards,
            }),
        }
    }

    pub async fn submit(&self, text: String) -> anyhow::Result<Uuid> {
        self.submit_prompt(text, None).await
    }

    pub async fn submit_prompt(
        &self,
        text: String,
        research: Option<ResearchRequest>,
    ) -> anyhow::Result<Uuid> {
        anyhow::ensure!(
            research.is_none() || self.inner.may_research,
            t!(RESEARCH_NEEDS_LOCAL_SESSION).to_string()
        );
        if research.is_none() && is_swarm_command(&text) {
            swarm_task(&text, self.has_workers().await?)?;
        }
        self.admit(self.inner.queue.submit_prompt(text, research))
            .await
    }

    async fn has_workers(&self) -> anyhow::Result<bool> {
        if !self.inner.runs_workers {
            return Ok(false);
        }
        let chosen = self.inner.orchestration_override.lock().await.clone();
        Ok(match chosen {
            OrchestrationOverride::Override(active) => active.is_some(),
            OrchestrationOverride::Inherit => {
                let settings = self.inner.store.load_settings().await?;
                settings.active_orchestration().is_some()
            }
        })
    }

    async fn admit(
        &self,
        submission: impl Future<Output = anyhow::Result<Uuid>>,
    ) -> anyhow::Result<Uuid> {
        let admission = self
            .admission_while_open()
            .await
            .ok_or_else(|| anyhow::anyhow!(t!(SESSION_CANNOT_ACCEPT_PROMPTS).to_string()))?;
        let id = submission.await?;
        drop(admission);
        self.inner.shared.notify.notify_one();
        Ok(id)
    }

    pub(super) async fn admission_while_open(&self) -> Option<MutexGuard<'_, Admission>> {
        let shared = &self.inner.shared;
        let mut admission = shared.admission.lock().await;
        if shared.cancellation.is_cancelled() || self.driver_finished().await {
            admission.closed = true;
            shared.cancellation.cancel();
        }
        (!admission.closed).then_some(admission)
    }

    pub async fn cancel(&self, id: Uuid) -> anyhow::Result<bool> {
        let queue = &self.inner.queue;
        if queue.cancel_active(id).await? {
            return Ok(true);
        }
        match self.admission_while_open().await {
            Some(_admission) => queue.withdraw(id).await,
            None => Ok(false),
        }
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

    pub async fn active_mode(&self) -> Option<String> {
        let desired = self.inner.shared.desired_mode.lock().await.mode.clone();
        match desired {
            Some(mode) => Some(mode),
            None => {
                let controls = self.inner.shared.controls.read().await;
                controls.current_mode().map(str::to_owned)
            }
        }
    }

    pub async fn clear_orchestration_override(&self) -> Option<ActiveOrchestration> {
        let mut current = self.inner.orchestration_override.lock().await;
        match std::mem::replace(&mut *current, OrchestrationOverride::Inherit) {
            OrchestrationOverride::Override(previous) => previous,
            OrchestrationOverride::Inherit => None,
        }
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

    pub fn driver_error(&self) -> Option<String> {
        self.inner.shared.failure.borrow().clone()
    }

    pub async fn driver_failed(&self) {
        let mut failure = self.inner.shared.failure.subscribe();
        let _ = failure.wait_for(Option::is_some).await;
    }

    pub async fn is_finished(&self) -> bool {
        self.driver_finished().await
    }

    async fn driver_finished(&self) -> bool {
        let driver = self.inner.driver.lock().await;
        driver
            .as_ref()
            .is_none_or(tokio::task::JoinHandle::is_finished)
    }

    pub async fn stop(&self) {
        {
            let mut admission = self.inner.shared.admission.lock().await;
            admission.closed = true;
        }
        self.inner.shared.cancellation.cancel();
        let driver = self.inner.driver.lock().await.take();
        if let Some(mut driver) = driver {
            let store = &self.inner.store;
            let kept_waiting = async {
                tokio::time::sleep(WAIT_AT_THE_END).await;
                store.wait_for_storage_problem().await;
            };
            tokio::select! {
                _ = &mut driver => return,
                () = kept_waiting => {}
            }
            store
                .give_up_waiting(Some(self.inner.logical_session_id))
                .await;
            let _ = driver.await;
        }
    }
}
