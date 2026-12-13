use std::path::{Path, PathBuf};

use acpc_core::approvals::{BrokerCard, DecisionBroker};
use acpc_core::handoff::{HandoffSource, prepare_switch};
use acpc_core::orchestration::OrchestrationSession;
use acpc_core::turn_queue::TurnQueue;
use acpc_core::{ActiveOrchestration, LocalEventStore, Session, SessionLease, TierMode};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::launch_session::{self, LaunchInput};
use crate::tui_app::form_state::FormState;
use crate::tui_app::input::FusionApply;
use crate::tui_app::overlay_state::{ModelPickerState, ModelPickerTarget, Overlay};
use crate::tui_app::state::TuiState;
use crate::tui_app::text_input::TextInput;

pub struct ActiveSession {
    pub _lease: SessionLease,
    pub session: Session,
    pub logical_session_id: Uuid,
    pub broker: DecisionBroker,
    pub queue: TurnQueue,
    pub orch_session: OrchestrationSession,
}

impl ActiveSession {
    pub async fn shutdown(self) {
        self.orch_session.shutdown().await;
        self.session.shutdown().await;
    }
}

pub enum SessionBgResult {
    Started {
        op_id: u64,
        outcome: Result<launch_session::LaunchedSession, String>,
        notice: String,
    },
    Switched {
        op_id: u64,
        target: String,
        outcome: Result<Session, String>,
        post_model: Option<String>,
    },
}

pub struct StartSessionRequest {
    pub op_id: u64,
    pub local_cwd: PathBuf,
    pub harness_id: Option<String>,
    pub model_id: Option<String>,
    pub import_native: Option<String>,
    pub notice: String,
}

pub fn spawn_start_session(
    store: LocalEventStore,
    req: StartSessionRequest,
    cancel: CancellationToken,
    tx: mpsc::UnboundedSender<SessionBgResult>,
) {
    let StartSessionRequest {
        op_id,
        local_cwd,
        harness_id,
        model_id,
        import_native,
        notice,
    } = req;
    tokio::spawn(async move {
        let outcome = tokio::select! {
            _ = cancel.cancelled() => Err("Connection cancelled.".to_owned()),
            res = start_new_session_raw(
                &store,
                &local_cwd,
                harness_id.as_deref(),
                model_id.as_deref(),
                import_native.as_deref(),
            ) => res.map_err(|e| e.to_string()),
        };
        let _ = tx.send(SessionBgResult::Started {
            op_id,
            outcome,
            notice,
        });
    });
}

pub fn spawn_resume_session(
    op_id: u64,
    store: LocalEventStore,
    logical_session_id: Uuid,
    model_override: Option<String>,
    cancel: CancellationToken,
    tx: mpsc::UnboundedSender<SessionBgResult>,
) {
    tokio::spawn(async move {
        let short = logical_session_id.to_string()[..8].to_owned();
        let outcome = tokio::select! {
            _ = cancel.cancelled() => Err("Resume cancelled.".to_owned()),
            res = resume_existing_raw(&store, logical_session_id, model_override.as_deref()) => {
                res.map_err(|e| e.to_string())
            }
        };
        let _ = tx.send(SessionBgResult::Started {
            op_id,
            outcome,
            notice: format!("Resumed session #{short}."),
        });
    });
}

pub struct SwitchHarnessRequest {
    pub op_id: u64,
    pub logical_session_id: Uuid,
    pub local_cwd: PathBuf,
    pub from_harness: String,
    pub target: String,
    pub post_model: Option<String>,
}

pub fn spawn_switch_harness(
    store: LocalEventStore,
    req: SwitchHarnessRequest,
    cancel: CancellationToken,
    tx: mpsc::UnboundedSender<SessionBgResult>,
) {
    let SwitchHarnessRequest {
        op_id,
        logical_session_id,
        local_cwd,
        from_harness,
        target,
        post_model,
    } = req;
    tokio::spawn(async move {
        let outcome = tokio::select! {
            _ = cancel.cancelled() => Err("Switch cancelled.".to_owned()),
            res = async {
                let registry = store.load_registry().await?;
                prepare_switch(
                    &store,
                    logical_session_id,
                    &registry,
                    &local_cwd,
                    HandoffSource {
                        harness_id: from_harness.as_str(),
                        is_local: true,
                    },
                    &target,
                )
                .await
            } => res.map_err(|e| e.to_string()),
        };
        let _ = tx.send(SessionBgResult::Switched {
            op_id,
            target,
            outcome,
            post_model,
        });
    });
}

pub async fn start_new_session_raw(
    store: &LocalEventStore,
    local_cwd: &Path,
    harness_id: Option<&str>,
    model_id: Option<&str>,
    import_native: Option<&str>,
) -> anyhow::Result<launch_session::LaunchedSession> {
    let registry = store.load_registry().await?;
    let settings = store.load_settings().await?;
    let chosen_harness = harness_id
        .or_else(|| settings.effective_lead(&registry))
        .ok_or_else(|| anyhow::anyhow!("no harness configured"))?;
    let chosen_model = model_id.or_else(|| {
        if settings.lead_harness.as_deref() == Some(chosen_harness) {
            settings.lead_model.as_deref()
        } else {
            None
        }
    });
    launch_session::start(LaunchInput {
        registry: &registry,
        store,
        cwd: Some(local_cwd),
        harness_id: Some(chosen_harness),
        model_id: chosen_model,
        import_native,
        resume: None,
        forms: true,
    })
    .await
}

pub async fn resume_existing_raw(
    store: &LocalEventStore,
    logical_session_id: Uuid,
    model_override: Option<&str>,
) -> anyhow::Result<launch_session::LaunchedSession> {
    let registry = store.load_registry().await?;
    launch_session::start(LaunchInput {
        registry: &registry,
        store,
        cwd: None,
        harness_id: None,
        model_id: model_override,
        import_native: None,
        resume: Some(logical_session_id),
        forms: true,
    })
    .await
}

pub async fn finalize_active(
    launched: launch_session::LaunchedSession,
    store: &LocalEventStore,
    state: &mut TuiState,
) -> ActiveSession {
    let logical_session_id = launched.logical_session_id;
    let controls = launched.session.controls().clone();
    state.local_cwd = launched.local_cwd.clone();
    state.reset_for_session(logical_session_id, launched.harness_id, controls);
    refresh_events(store, logical_session_id, state).await;
    ActiveSession {
        _lease: launched.session_lease,
        session: launched.session,
        logical_session_id,
        broker: DecisionBroker::new(store.clone(), logical_session_id),
        queue: TurnQueue::new(store.clone(), logical_session_id),
        orch_session: OrchestrationSession::default(),
    }
}

pub async fn build_active_model_picker(
    store: &LocalEventStore,
    state: &TuiState,
    initial_query: String,
) -> ModelPickerState {
    let mut models = state.controls.models.clone();
    if models.is_empty() && !state.harness.is_empty() {
        if let Some(cached) = state
            .cached_setup
            .as_ref()
            .and_then(|snap| snap.harness_models.get(&state.harness))
        {
            models = cached.clone();
        } else {
            models = store
                .list_harness_models(&state.harness)
                .await
                .unwrap_or_default();
        }
    }
    ModelPickerState {
        title: if state.harness.is_empty() {
            "Model".to_owned()
        } else {
            format!("Model · {}", state.harness)
        },
        harness_id: state.harness.clone(),
        models,
        current_model: state.controls.current_model.clone(),
        query: TextInput::new(initial_query),
        selected: 0,
        scroll: 0,
        allow_save_default: !state.harness.is_empty(),
        target: ModelPickerTarget::ActiveSession,
        return_to_setup: None,
    }
}

pub fn orchestration_from_apply(apply: &FusionApply) -> Option<ActiveOrchestration> {
    match apply.tier_mode {
        TierMode::Solo => None,
        TierMode::TwoTier => apply
            .worker_harness
            .clone()
            .map(|worker| ActiveOrchestration {
                middle: None,
                middle_model: None,
                worker,
                worker_model: apply.worker_model.clone(),
            }),
        TierMode::ThreeTier => apply
            .worker_harness
            .clone()
            .map(|worker| ActiveOrchestration {
                middle: apply.middle_harness.clone(),
                middle_model: apply.middle_model.clone(),
                worker,
                worker_model: apply.worker_model.clone(),
            }),
    }
}

pub async fn open_pending_form(active: Option<&ActiveSession>, state: &mut TuiState) {
    open_pending_form_from_broker(active.map(|live| &live.broker), state).await;
}

pub async fn open_pending_form_from_broker(broker: Option<&DecisionBroker>, state: &mut TuiState) {
    let Some(first) = state.pending_forms.first() else {
        return;
    };
    if let Some(broker) = broker {
        let cards = broker.cards().await;
        if let Some(BrokerCard::Form(view)) = cards
            .into_iter()
            .find(|card| card.decision_id() == first.decision_id)
        {
            state.overlay = Some(Overlay::Form(FormState::from_view(&view)));
            return;
        }
    }
    state.overlay = Some(Overlay::Form(FormState::from_card(first)));
}

pub async fn perform_switch(
    active: &mut ActiveSession,
    store: &LocalEventStore,
    local_cwd: &Path,
    target: &str,
    state: &mut TuiState,
) {
    if target.is_empty() || target == state.harness.as_str() {
        return;
    }
    let Ok(registry) = store.load_registry().await else {
        state.notice = "Switch failed: registry unavailable.".to_owned();
        return;
    };
    match prepare_switch(
        store,
        active.logical_session_id,
        &registry,
        local_cwd,
        HandoffSource {
            harness_id: state.harness.as_str(),
            is_local: true,
        },
        target,
    )
    .await
    {
        Ok(replacement) => {
            let old_orch = std::mem::take(&mut active.orch_session);
            old_orch.shutdown().await;
            state.controls = replacement.controls().clone();
            let old = std::mem::replace(&mut active.session, replacement);
            old.shutdown().await;
            active.broker = DecisionBroker::new(store.clone(), active.logical_session_id);
            state.harness = target.to_owned();
            state.notice = format!("Switched to {target}.");
        }
        Err(error) => {
            state.notice = format!("Switch failed: {error}");
        }
    }
}

pub async fn refresh_events(
    store: &LocalEventStore,
    logical_session_id: Uuid,
    state: &mut TuiState,
) {
    if let Ok(events) = store.replay(logical_session_id, state.last_seq).await {
        for event in &events {
            state.apply_event(event);
        }
    }
}
