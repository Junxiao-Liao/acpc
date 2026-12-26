use std::mem;
use std::path::PathBuf;
use std::sync::Arc;

use acpc_protocol::capabilities::{SessionConfigOption, SessionControls};
use acpc_protocol::events::Event;
use anyhow::anyhow;
use rust_i18n::t;
use tokio::sync::{Mutex, mpsc};
use uuid::Uuid;

use super::strings::SESSION_RECOVERY_UNAVAILABLE;
use crate::approvals::DecisionBroker;
use crate::driver_error::{DriverError, classify_driver_error};
use crate::live_session::admission::Shared;
use crate::live_session::driver_turn::{ModeOwner, execute_turn, orchestration_plan};
use crate::live_session::switch_request::{
    ModelConfigRequest, ModelConfigRequestKind, SwitchRequest,
};
use crate::live_session::{driver_turn, switch_driver};
use crate::local_events::LocalEventStore;
use crate::model_effort::{
    apply_thought_level_if_available, persist_remembered_thought_level,
    restore_remembered_thought_level_for_tier,
};
use crate::orchestration::OrchestrationSession;
use crate::registry::ActiveOrchestration;
use crate::session::Session;
use crate::session_recovery::{SavedSession, record_harness_loss, reopen_saved_session};
use crate::turn_queue::{QueuedTurn, TurnOutcome, TurnQueue};

#[derive(Clone)]
pub(crate) enum OrchestrationOverride {
    Inherit,
    Override(Option<ActiveOrchestration>),
}

pub(super) struct DriverInput {
    pub store: LocalEventStore,
    pub logical_session_id: Uuid,
    pub local_cwd: Option<PathBuf>,
    pub queue: TurnQueue,
    pub broker: DecisionBroker,
    pub shared: Shared,
    pub switches: mpsc::Receiver<SwitchRequest>,
    pub model_configs: mpsc::Receiver<ModelConfigRequest>,
    pub orchestration_override: Arc<Mutex<OrchestrationOverride>>,
}

impl DriverInput {
    pub(super) fn mode_owner(&self) -> ModeOwner<'_> {
        ModeOwner {
            store: &self.store,
            logical_session_id: self.logical_session_id,
            shared: &self.shared,
            broker: &self.broker,
        }
    }
}

enum HarnessState {
    Connected(Box<Session>),
    Disconnected,
}

impl HarnessState {
    fn connected_mut(&mut self) -> Option<&mut Session> {
        match self {
            Self::Connected(session) => Some(session.as_mut()),
            Self::Disconnected => None,
        }
    }
}

pub(super) async fn run(session: Session, mut input: DriverInput) -> anyhow::Result<()> {
    let forms = session.uses_forms();
    let mut harness = HarnessState::Connected(Box::new(session));
    let mut orch_session: Option<OrchestrationSession> = None;
    let mut last_orch: Option<ActiveOrchestration> = None;
    let result = drive(
        &mut harness,
        forms,
        &mut input,
        &mut orch_session,
        &mut last_orch,
    )
    .await;
    if result.is_err() {
        input.queue.cancel_active_turn().await;
    }
    input.shared.admission.lock().await.closed = true;
    input.shared.cancellation.cancel();
    let mut cleanup = input.queue.discard_waiting().await.err();
    if let Err(error) = input.broker.cancel_all_pending().await
        && cleanup.is_none()
    {
        cleanup = Some(error);
    }
    if let Some(orchestration) = orch_session {
        orchestration.shutdown().await;
    }
    if let HarnessState::Connected(session) = harness {
        session.shutdown().await;
    }
    match result {
        Err(error) => Err(error),
        Ok(()) => match cleanup {
            Some(error) => Err(error),
            None => Ok(()),
        },
    }
}

async fn drive(
    harness: &mut HarnessState,
    forms: bool,
    input: &mut DriverInput,
    orch_session: &mut Option<OrchestrationSession>,
    last_orch: &mut Option<ActiveOrchestration>,
) -> anyhow::Result<()> {
    loop {
        if input.shared.cancellation.is_cancelled() {
            break;
        }
        if let Some(turn) = input.queue.begin_next().await? {
            Box::pin(run_turn(
                harness,
                input,
                forms,
                turn,
                orch_session,
                last_orch,
            ))
            .await?;
            continue;
        }
        tokio::select! {
            _ = input.shared.cancellation.cancelled() => break,
            _ = input.shared.notify.notified() => {}
            idle = async {
                if let HarnessState::Connected(session) = &mut *harness {
                    session.receive_idle_update().await
                } else {
                    std::future::pending::<anyhow::Result<Option<serde_json::Value>>>().await
                }
            } => {
                handle_idle_update(harness, input, idle).await?;
            }
            Some(request) = input.switches.recv() => {
                Box::pin(handle_switch(harness, input, forms, orch_session, last_orch, request)).await;
            }
            Some(request) = input.model_configs.recv() => {
                Box::pin(handle_model_config(harness, input, forms, request)).await;
            }
        }
    }
    input.queue.cancel_active_turn().await;
    Ok(())
}

async fn run_turn(
    harness: &mut HarnessState,
    input: &mut DriverInput,
    forms: bool,
    turn: QueuedTurn,
    orch_session: &mut Option<OrchestrationSession>,
    last_orch: &mut Option<ActiveOrchestration>,
) -> anyhow::Result<()> {
    let ready = Box::pin(prepare_harness(harness, input, forms, &turn)).await;
    if let Err(error) = ready {
        if matches!(
            classify_driver_error(&error),
            Some(DriverError::HistoryWriteFailed(_))
        ) {
            return Err(error);
        }
        let reason = format!("{error:#}");
        return input
            .queue
            .finish_with_reason(turn.id, TurnOutcome::Failed, Some(reason))
            .await;
    }
    let Some(session) = harness.connected_mut() else {
        return Err(anyhow!(t!(SESSION_RECOVERY_UNAVAILABLE).to_string()));
    };
    match Box::pin(execute_turn(session, input, turn, orch_session, last_orch)).await {
        Ok(()) => Ok(()),
        Err(error) => go_on_without_harness(harness, input, error).await,
    }
}

async fn handle_idle_update(
    harness: &mut HarnessState,
    input: &mut DriverInput,
    idle: anyhow::Result<Option<serde_json::Value>>,
) -> anyhow::Result<()> {
    let update = match idle {
        Err(error) => return go_on_without_harness(harness, input, error).await,
        Ok(update) => update,
    };
    if let Some(update) = update {
        let control_changed = matches!(
            update
                .get("sessionUpdate")
                .and_then(serde_json::Value::as_str),
            Some("config_option_update" | "current_model_update")
        );
        let events = driver_turn::follow_lead_update(&input.shared, &input.broker, update)
            .await
            .into_iter()
            .map(|update| Event::AgentUpdate { update })
            .collect();
        let _ = input
            .store
            .append_batch(input.logical_session_id, events)
            .await;
        if control_changed
            && let Ok(binding) = input.store.latest_binding(input.logical_session_id).await
            && let Some(session) = harness.connected_mut()
        {
            crate::model_effort::record_session_model_effort_options(
                session,
                &input.store,
                &binding.harness_id,
            )
            .await;
        }
        if let Some(session) = harness.connected_mut() {
            *input.shared.controls.write().await = session.controls().clone();
        }
    }
    Ok(())
}

async fn handle_switch(
    harness: &mut HarnessState,
    input: &mut DriverInput,
    forms: bool,
    orch_session: &mut Option<OrchestrationSession>,
    last_orch: &mut Option<ActiveOrchestration>,
    request: SwitchRequest,
) {
    if let Err(error) = Box::pin(recover_harness(harness, input, forms)).await {
        input.shared.admission.lock().await.switching = false;
        let _ = request.reply.send(Err(error));
        return;
    }
    let Some(session) = harness.connected_mut() else {
        let error = anyhow!(t!(SESSION_RECOVERY_UNAVAILABLE).to_string());
        input.shared.admission.lock().await.switching = false;
        let _ = request.reply.send(Err(error));
        return;
    };
    let orchestration = match orchestration_plan(input).await {
        Ok(plan) => plan.map(|plan| plan.active),
        Err(error) => {
            input.shared.admission.lock().await.switching = false;
            let _ = request.reply.send(Err(error));
            return;
        }
    };
    if Box::pin(switch_driver::switch(
        session,
        input.mode_owner(),
        request,
        orchestration,
    ))
    .await
    {
        if let Some(orchestration) = mem::take(orch_session) {
            orchestration.shutdown().await;
        }
        *last_orch = None;
    }
}

async fn handle_model_config(
    harness: &mut HarnessState,
    input: &mut DriverInput,
    forms: bool,
    request: ModelConfigRequest,
) {
    if let Err(error) = Box::pin(recover_harness(harness, input, forms)).await {
        input.shared.admission.lock().await.switching = false;
        let _ = request.reply.send(Err(error));
        return;
    }
    let Some(session) = harness.connected_mut() else {
        let error = anyhow!(t!(SESSION_RECOVERY_UNAVAILABLE).to_string());
        input.shared.admission.lock().await.switching = false;
        let _ = request.reply.send(Err(error));
        return;
    };
    let result = apply_model_config_request(session, input, &request.kind).await;
    if result.is_ok() {
        record_model_config_applied(session, input, &request.kind).await;
    }
    input.shared.admission.lock().await.switching = false;
    let _ = request.reply.send(result);
}

async fn apply_model_config_request(
    session: &mut Session,
    input: &DriverInput,
    kind: &ModelConfigRequestKind,
) -> anyhow::Result<()> {
    match kind {
        ModelConfigRequestKind::SelectModel(model_id) => session.set_model(model_id).await,
        ModelConfigRequestKind::SetThoughtLevel(level) => session.set_thought_level(level).await,
        ModelConfigRequestKind::SetMode(mode_id) => {
            session.set_mode(mode_id).await?;
            input.mode_owner().adopt_changed_mode(session).await;
            Ok(())
        }
    }
}

async fn record_model_config_applied(
    session: &mut Session,
    input: &DriverInput,
    kind: &ModelConfigRequestKind,
) {
    if let ModelConfigRequestKind::SelectModel(model_id) = kind {
        let _ = input
            .store
            .append(
                input.logical_session_id,
                Event::AgentUpdate {
                    update: serde_json::json!({
                        "sessionUpdate": "current_model_update",
                        "currentModelId": model_id,
                    }),
                },
            )
            .await;
        if let Ok(binding) = input.store.latest_binding(input.logical_session_id).await {
            crate::model_effort::record_session_model_effort_options(
                session,
                &input.store,
                &binding.harness_id,
            )
            .await;
            restore_remembered_thought_level_for_tier(
                session,
                &input.store,
                &binding.harness_id,
                Some(model_id),
                Some(acpc_protocol::orchestration::Tier::Lead),
            )
            .await;
        }
    }
    *input.shared.controls.write().await = session.controls().clone();
    if let ModelConfigRequestKind::SetThoughtLevel(level) = kind {
        persist_remembered_thought_level(session, &input.store, input.logical_session_id, level)
            .await;
    }
}

async fn go_on_without_harness(
    harness: &mut HarnessState,
    input: &DriverInput,
    error: anyhow::Error,
) -> anyhow::Result<()> {
    let can_start_again = input.local_cwd.is_some()
        && matches!(
            classify_driver_error(&error),
            Some(
                DriverError::HarnessDisconnected(_)
                    | DriverError::HarnessCrashed(_)
                    | DriverError::ProtocolViolation(_)
                    | DriverError::TurnTimeout(_)
            )
        );
    if !can_start_again {
        return Err(error);
    }
    let previous = mem::replace(harness, HarnessState::Disconnected);
    if let HarnessState::Connected(session) = previous {
        session.shutdown().await;
    }
    record_harness_loss(&input.store, input.logical_session_id, &error).await;
    Ok(())
}

fn thought_level(controls: &SessionControls) -> Option<&str> {
    controls
        .thought_level_option()
        .and_then(SessionConfigOption::current_value_str)
}

async fn keep_chosen_model(recovered: &mut Session, shared: &Shared) {
    let chosen = shared.controls.read().await.clone();
    if let Some(model_id) = chosen.current_model.as_deref()
        && recovered.controls().current_model.as_deref() != Some(model_id)
    {
        let _ = recovered.set_model(model_id).await;
    }
    if let Some(level) = thought_level(&chosen)
        && thought_level(recovered.controls()) != Some(level)
    {
        let _ = apply_thought_level_if_available(recovered, level).await;
    }
}

async fn prepare_harness(
    harness: &mut HarnessState,
    input: &DriverInput,
    forms: bool,
    turn: &QueuedTurn,
) -> anyhow::Result<()> {
    if turn.research.is_none() {
        close_session_without_delegation(harness, input).await;
    }
    recover_harness(harness, input, forms).await
}

async fn close_session_without_delegation(harness: &mut HarnessState, input: &DriverInput) {
    let lacks_delegation = harness.connected_mut().is_some_and(|session| {
        let capabilities = session.negotiated.capabilities;
        session.delegation.is_none() && (capabilities.load || capabilities.resume)
    });
    if input.local_cwd.is_none() || !lacks_delegation {
        return;
    }
    if let Ok(Some(_)) = orchestration_plan(input).await
        && let HarnessState::Connected(session) = mem::replace(harness, HarnessState::Disconnected)
    {
        session.shutdown().await;
    }
}

async fn recover_harness(
    harness: &mut HarnessState,
    input: &DriverInput,
    forms: bool,
) -> anyhow::Result<()> {
    if harness.connected_mut().is_some() {
        return Ok(());
    }
    let Some(cwd) = input.local_cwd.clone() else {
        return Err(anyhow!(t!(SESSION_RECOVERY_UNAVAILABLE).to_string()));
    };
    let orchestration = orchestration_plan(input).await?.map(|plan| plan.active);
    let registry = input.store.load_registry().await?;
    let reopened = Box::pin(reopen_saved_session(SavedSession {
        store: &input.store,
        registry: &registry,
        logical_session_id: input.logical_session_id,
        local_cwd: &cwd,
        forms,
        orchestration,
    }))
    .await?;
    let mut recovered = reopened.session;
    recovered
        .record_notices(&input.store, input.logical_session_id)
        .await?;
    let mode_before = input.shared.desired_mode.lock().await.clone();
    if let Some(mode) = mode_before {
        let resolved = match recovered.set_mode_or_manual_fallback(&mode).await {
            Ok(resolved) => resolved,
            Err(error) => {
                recovered.shutdown().await;
                return Err(error);
            }
        };
        *input.shared.desired_mode.lock().await = Some(resolved.clone());
        input
            .broker
            .set_native_auto(recovered.controls().supports_native_auto_mode());
        input
            .broker
            .follow_harness_policy(recovered.decision_policy())
            .await;
    }
    keep_chosen_model(&mut recovered, &input.shared).await;
    *input.shared.controls.write().await = recovered.controls().clone();
    *harness = HarnessState::Connected(Box::new(recovered));
    Ok(())
}
