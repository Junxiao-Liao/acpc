use std::mem;
use std::path::PathBuf;
use std::sync::Arc;

use acpc_protocol::events::Event;
use anyhow::anyhow;
use rust_i18n::t;
use tokio::sync::{Mutex, mpsc};
use uuid::Uuid;

use super::strings::{IDLE_HARNESS_DISCONNECTED, SESSION_RECOVERY_UNAVAILABLE};
use crate::approvals::DecisionBroker;
use crate::driver_error::{DriverError, classify_driver_error};
use crate::handoff::{HandoffSource, record_switch, stage_switch};
use crate::live_session::driver_turn::{execute_turn, orchestration_plan};
use crate::live_session::handle::Shared;
use crate::live_session::switch_driver;
use crate::live_session::switch_request::{
    ModelConfigRequest, ModelConfigRequestKind, SwitchRequest,
};
use crate::local_events::LocalEventStore;
use crate::logical_resume::resume_logical_session;
use crate::model_effort::{
    persist_remembered_thought_level, restore_remembered_thought_level_for_tier,
};
use crate::orchestration::OrchestrationSession;
use crate::registry::ActiveOrchestration;
use crate::session::Session;
use crate::turn_queue::{TurnOutcome, TurnQueue};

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

enum HarnessState {
    Connected(Session),
    Disconnected,
}

impl HarnessState {
    fn connected_mut(&mut self) -> Option<&mut Session> {
        match self {
            Self::Connected(session) => Some(session),
            Self::Disconnected => None,
        }
    }
}

pub(super) async fn run(session: Session, mut input: DriverInput) -> anyhow::Result<()> {
    let forms = session.uses_forms();
    let mut harness = HarnessState::Connected(session);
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
            if let Err(error) = recover_harness(harness, input, forms).await {
                if matches!(
                    classify_driver_error(&error),
                    Some(DriverError::HistoryWriteFailed(_))
                ) {
                    return Err(error);
                }
                let reason = format!("{error:#}");
                input
                    .queue
                    .finish_with_reason(turn.id, TurnOutcome::Failed, Some(reason))
                    .await?;
                continue;
            }
            let Some(session) = harness.connected_mut() else {
                return Err(anyhow!(t!(SESSION_RECOVERY_UNAVAILABLE).to_string()));
            };
            execute_turn(session, input, turn, orch_session, last_orch).await?;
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
                handle_switch(harness, input, forms, orch_session, last_orch, request).await;
            }
            Some(request) = input.model_configs.recv() => {
                handle_model_config(harness, input, forms, request).await;
            }
        }
    }
    input.queue.cancel_active_turn().await;
    Ok(())
}

async fn handle_idle_update(
    harness: &mut HarnessState,
    input: &mut DriverInput,
    idle: anyhow::Result<Option<serde_json::Value>>,
) -> anyhow::Result<()> {
                let update = match idle {
                    Err(error)
                        if input.local_cwd.is_some() && harness_disconnected(&error) =>
                    {
                        disconnect_harness(harness, input, error).await;
                        return Ok(());
                    }
                    result => result?,
                };
                if let Some(update) = update {
                    let control_changed = matches!(
                        update.get("sessionUpdate").and_then(serde_json::Value::as_str),
                        Some("config_option_update" | "current_model_update")
                    );
                    let _ = input
                        .store
                        .append(
                            input.logical_session_id,
                            Event::AgentUpdate {
                                update: update.clone(),
                            },
                        )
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
                if let Err(error) = recover_harness(harness, input, forms).await {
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
                if switch_driver::switch(
                    session,
                    &input.store,
                    input.logical_session_id,
                    &input.shared,
                    &input.broker,
                    request,
                    orchestration,
                )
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
                if let Err(error) = recover_harness(harness, input, forms).await {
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
                let result = match &request.kind {
                    ModelConfigRequestKind::SelectModel(model_id) => session.set_model(model_id).await,
                    ModelConfigRequestKind::SetThoughtLevel(level) => session.set_thought_level(level).await,
                    ModelConfigRequestKind::SetMode(mode_id) => {
                        let applied = session.set_mode(mode_id).await;
                        if let Ok(resolved) = &applied {
                            *input.shared.desired_mode.lock().await = Some(resolved.clone());
                            *input.shared.desired_mode_pending.lock().await = false;
                            input
                                .broker
                                .set_native_auto(session.controls().supports_native_auto_mode());
                            input
                                .broker
                                .set_policy(session.controls().classify_mode(resolved))
                                .await;
                            let _ = input
                                .store
                                .append(
                                    input.logical_session_id,
                                    Event::AgentUpdate {
                                        update: serde_json::json!({
                                            "sessionUpdate": "current_mode_update",
                                            "currentModeId": resolved,
                                        }),
                                    },
                                )
                                .await;
                        }
                        applied.map(|_| ())
                    }
                };
                if result.is_ok() {
                    if let ModelConfigRequestKind::SelectModel(model_id) = &request.kind {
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
                    if let ModelConfigRequestKind::SetThoughtLevel(level) = &request.kind {
                        persist_remembered_thought_level(
                            session,
                            &input.store,
                            input.logical_session_id,
                            level,
                        )
                        .await;
                    }
                }
                input.shared.admission.lock().await.switching = false;
                let _ = request.reply.send(result);
}

fn harness_disconnected(error: &anyhow::Error) -> bool {
    matches!(
        classify_driver_error(error),
        Some(DriverError::HarnessDisconnected(_) | DriverError::HarnessCrashed(_))
    )
}

async fn disconnect_harness(harness: &mut HarnessState, input: &DriverInput, error: anyhow::Error) {
    let previous = mem::replace(harness, HarnessState::Disconnected);
    if let HarnessState::Connected(session) = previous {
        session.shutdown().await;
    }
    crate::diagnostics::log_error(
        "live_session",
        "idle_harness_disconnected",
        format!("idle harness disconnected: {error:#}"),
        crate::diagnostics::LogFields::new().session(input.logical_session_id.to_string()),
    );
    let _ = input
        .store
        .append(
            input.logical_session_id,
            Event::AgentUpdate {
                update: serde_json::json!({
                    "sessionUpdate": "session_notice",
                    "message": t!(IDLE_HARNESS_DISCONNECTED).to_string(),
                }),
            },
        )
        .await;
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
    let binding = input.store.latest_binding(input.logical_session_id).await?;
    let registry = input.store.load_registry().await?;
    let orchestration = orchestration_plan(input).await?.map(|plan| plan.active);
    let registered = registry.harness(&binding.harness_id)?;
    let native =
        resume_logical_session(registered, &cwd, &binding, forms, orchestration.as_ref()).await;
    let mut recovered = match native {
        Ok(session) => session,
        Err(native_error) => {
            crate::diagnostics::log_error(
                "live_session",
                "native_resume_failed",
                format!("native harness resume failed during idle recovery: {native_error:#}"),
                crate::diagnostics::LogFields::new()
                    .session(input.logical_session_id.to_string())
                    .harness(binding.harness_id.clone()),
            );
            let (session, events) = stage_switch(
                &input.store,
                input.logical_session_id,
                &registry,
                &cwd,
                HandoffSource {
                    harness_id: &binding.harness_id,
                    is_local: true,
                },
                &binding.harness_id,
                orchestration,
            )
            .await?;
            record_switch(&input.store, input.logical_session_id, session, events).await?
        }
    };
    if let Some(mode) = input.shared.desired_mode.lock().await.clone() {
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
            .set_policy(recovered.controls().classify_mode(&resolved))
            .await;
    }
    *input.shared.controls.write().await = recovered.controls().clone();
    *harness = HarnessState::Connected(recovered);
    Ok(())
}
