use std::path::Path;

use acpc_core::approvals::{BrokerCard, DecisionBroker};
use acpc_core::handoff::{HandoffSource, prepare_switch};
use acpc_core::orchestration::OrchestrationSession;
use acpc_core::turn_queue::TurnQueue;
use acpc_core::{
    ActiveOrchestration, LocalEventStore, Session, SessionLease, TierMode, cached_registry_catalog,
};
use uuid::Uuid;

use crate::launch_session::{self, LaunchInput};
use crate::tui_app::form_state::FormState;
use crate::tui_app::input::FusionApply;
use crate::tui_app::overlay_state::{FusionOverlay, HarnessesOverlay, Overlay};
use crate::tui_app::state::TuiState;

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

pub async fn start_new_session(
    store: &LocalEventStore,
    local_cwd: &Path,
    harness_id: Option<&str>,
    model_id: Option<&str>,
    import_native: Option<&str>,
    state: &mut TuiState,
) -> anyhow::Result<ActiveSession> {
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
    let launched = launch_session::start(LaunchInput {
        registry: &registry,
        store,
        cwd: Some(local_cwd),
        harness_id: Some(chosen_harness),
        model_id: chosen_model,
        import_native,
        resume: None,
        forms: true,
    })
    .await?;
    Ok(finalize_active(launched, store, state).await)
}

pub async fn resume_existing_session(
    store: &LocalEventStore,
    _local_cwd: &Path,
    logical_session_id: Uuid,
    model_override: Option<&str>,
    state: &mut TuiState,
) -> anyhow::Result<ActiveSession> {
    let registry = store.load_registry().await?;
    let launched = launch_session::start(LaunchInput {
        registry: &registry,
        store,
        cwd: None,
        harness_id: None,
        model_id: model_override,
        import_native: None,
        resume: Some(logical_session_id),
        forms: true,
    })
    .await?;
    state.local_cwd = launched.local_cwd.clone();
    Ok(finalize_active(launched, store, state).await)
}

async fn finalize_active(
    launched: launch_session::LaunchedSession,
    store: &LocalEventStore,
    state: &mut TuiState,
) -> ActiveSession {
    let logical_session_id = launched.logical_session_id;
    let controls = launched.session.controls().clone();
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
    let registry = match store.load_registry().await {
        Ok(registry) => registry,
        Err(error) => {
            state.notice = format!("Switch failed: {error}");
            return;
        }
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

pub async fn apply_fusion_settings(
    active: &mut Option<ActiveSession>,
    store: &LocalEventStore,
    local_cwd: &Path,
    apply: FusionApply,
    state: &mut TuiState,
) {
    let next_orch = match apply.tier_mode {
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
    };

    if apply.save_default
        && let Ok(mut settings) = store.load_settings().await
    {
        settings.tier_mode = apply.tier_mode;
        settings.lead_harness = Some(apply.lead_harness.clone());
        settings.lead_model = apply.lead_model.clone();
        settings.middle_harness = apply.middle_harness.clone();
        settings.middle_model = apply.middle_model.clone();
        settings.worker_harness = apply.worker_harness.clone();
        settings.worker_model = apply.worker_model.clone();
        settings.allow_automated_workers = apply.allow_automated_workers;
        if let Err(error) = store.save_settings(&settings).await {
            state.notice = format!("Could not save Fusion settings: {error}");
            return;
        }
    }

    let orch_changed = state.orchestration != next_orch;
    state.orchestration = next_orch;
    if state.orchestration.is_some() {
        state.show_workers_pane = true;
    }

    if let Some(live) = active.as_mut() {
        if orch_changed {
            let old_orch = std::mem::take(&mut live.orch_session);
            old_orch.shutdown().await;
            state.workers.clear();
        }
        if !apply.lead_harness.is_empty() && apply.lead_harness != state.harness {
            perform_switch(live, store, local_cwd, &apply.lead_harness, state).await;
        }
        if let Some(model_id) = apply.lead_model.as_deref()
            && state.controls.current_model.as_deref() != Some(model_id)
        {
            match live.session.set_model(model_id).await {
                Ok(()) => state.controls = live.session.controls().clone(),
                Err(error) => {
                    state.notice = format!("Fusion updated; model update failed: {error}");
                    return;
                }
            }
        }
    } else if !apply.lead_harness.is_empty() {
        match start_new_session(
            store,
            local_cwd,
            Some(&apply.lead_harness),
            apply.lead_model.as_deref(),
            None,
            state,
        )
        .await
        {
            Ok(started) => *active = Some(started),
            Err(error) => {
                state.notice = format!("Could not start session: {error}");
                return;
            }
        }
    }

    state.notice = if apply.save_default {
        format!("Applied & saved Fusion ({}).", state.tier_summary())
    } else {
        format!("Applied Fusion for session ({}).", state.tier_summary())
    };
}

pub async fn build_harnesses_overlay(
    store: &LocalEventStore,
    first_run: bool,
    status: String,
    status_is_error: bool,
) -> HarnessesOverlay {
    let configured = store
        .list_harnesses()
        .await
        .map(|map| map.into_iter().collect())
        .unwrap_or_default();
    let default_lead = store
        .load_settings()
        .await
        .ok()
        .and_then(|s| s.lead_harness);
    let catalog = cached_registry_catalog(store).await.unwrap_or_default();
    HarnessesOverlay {
        first_run,
        configured,
        registry_agents: catalog.agents,
        registry_synced_at_ms: catalog.synced_at_ms,
        filter: String::new(),
        filtering: false,
        default_lead,
        selected: 0,
        form: None,
        pending_consent: None,
        status,
        status_is_error,
    }
}

pub async fn build_fusion_overlay(store: &LocalEventStore, state: &TuiState) -> FusionOverlay {
    let harnesses = store.list_harnesses().await.unwrap_or_default();
    let mut settings = store.load_settings().await.unwrap_or_default();
    if let Some(active) = &state.orchestration {
        settings.tier_mode = active.tier_mode();
        settings.middle_harness = active.middle.clone();
        settings.middle_model = active.middle_model.clone();
        settings.worker_harness = Some(active.worker.clone());
        settings.worker_model = active.worker_model.clone();
        settings.allow_automated_workers = true;
    }
    let profiles = store.list_profiles().await.unwrap_or_default();
    FusionOverlay::from_state(
        &harnesses,
        &settings,
        &state.harness,
        state.controls.current_model.as_deref(),
        profiles,
    )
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
