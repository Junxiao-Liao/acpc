use std::mem;
use std::path::PathBuf;
use std::sync::Arc;

use acpc_protocol::events::Event;
use tokio::sync::{Mutex, mpsc};
use uuid::Uuid;

use crate::approvals::DecisionBroker;
use crate::live_session::driver_turn::{execute_turn, orchestration_plan};
use crate::live_session::handle::Shared;
use crate::live_session::switch_driver;
use crate::live_session::switch_request::{
    ModelConfigRequest, ModelConfigRequestKind, SwitchRequest,
};
use crate::local_events::LocalEventStore;
use crate::model_effort::{
    persist_remembered_thought_level, restore_remembered_thought_level_for_tier,
};
use crate::orchestration::OrchestrationSession;
use crate::registry::ActiveOrchestration;
use crate::session::Session;
use crate::turn_queue::TurnQueue;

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

pub(super) async fn run(mut session: Session, mut input: DriverInput) -> anyhow::Result<()> {
    let mut orch_session: Option<OrchestrationSession> = None;
    let mut last_orch: Option<ActiveOrchestration> = None;
    let result = drive(&mut session, &mut input, &mut orch_session, &mut last_orch).await;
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
    session.shutdown().await;
    match result {
        Err(error) => Err(error),
        Ok(()) => match cleanup {
            Some(error) => Err(error),
            None => Ok(()),
        },
    }
}

async fn drive(
    session: &mut Session,
    input: &mut DriverInput,
    orch_session: &mut Option<OrchestrationSession>,
    last_orch: &mut Option<ActiveOrchestration>,
) -> anyhow::Result<()> {
    loop {
        if input.shared.cancellation.is_cancelled() {
            break;
        }
        if let Some(turn) = input.queue.begin_next().await? {
            execute_turn(session, input, turn, orch_session, last_orch).await?;
            continue;
        }
        tokio::select! {
            _ = input.shared.cancellation.cancelled() => break,
            _ = input.shared.notify.notified() => {}
            idle = session.receive_idle_update() => {
                let update = idle?;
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
                    {
                        crate::model_effort::record_session_model_effort_options(
                            session,
                            &input.store,
                            &binding.harness_id,
                        )
                        .await;
                    }
                    *input.shared.controls.write().await = session.controls().clone();
                }
            }
            Some(request) = input.switches.recv() => {
                let orchestration = match orchestration_plan(input).await {
                    Ok(plan) => plan.map(|plan| plan.active),
                    Err(error) => {
                        input.shared.admission.lock().await.switching = false;
                        let _ = request.reply.send(Err(error));
                        continue;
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
            Some(request) = input.model_configs.recv() => {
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
                                .set_policy(acpc_protocol::approval_mode::classify_mode_id(resolved))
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
        }
    }
    input.queue.cancel_active_turn().await;
    Ok(())
}
