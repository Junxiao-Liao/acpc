use std::mem;
use std::path::PathBuf;
use std::sync::Arc;

use acpc_protocol::events::Event;
use anyhow::{anyhow, ensure};
use tokio::sync::{Mutex, mpsc};
use uuid::Uuid;

use crate::approvals::DecisionBroker;
use crate::live_session::handle::Shared;
use crate::live_session::switch_driver;
use crate::live_session::switch_request::{
    ModelConfigRequest, ModelConfigRequestKind, SwitchRequest,
};
use crate::local_events::LocalEventStore;
use crate::model_effort::{persist_remembered_thought_level, restore_remembered_thought_level};
use crate::orchestration::{OrchestrationConfig, OrchestrationSession};
use crate::registry::{ActiveOrchestration, Registry, TierMode};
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

struct OrchestrationPlan {
    registry: Registry,
    cwd: PathBuf,
    active: ActiveOrchestration,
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
                            input
                                .broker
                                .set_policy(acpc_protocol::approval_mode::classify_mode_id(resolved))
                                .await;
                            if let Some(orch) = orch_session.as_ref() {
                                orch.set_mode(resolved).await;
                            }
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
                            restore_remembered_thought_level(
                                session,
                                &input.store,
                                &binding.harness_id,
                                Some(model_id),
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

async fn orchestration_plan(input: &DriverInput) -> anyhow::Result<Option<OrchestrationPlan>> {
    let Some(cwd) = input.local_cwd.clone() else {
        return Ok(None);
    };
    let explicit = input.orchestration_override.lock().await.clone();
    let active = match explicit {
        OrchestrationOverride::Override(active) => active,
        OrchestrationOverride::Inherit => {
            let settings = input.store.load_settings().await?;
            let active = settings.active_orchestration();
            ensure!(
                settings.tier_mode == TierMode::Solo || active.is_some(),
                "invalid orchestration settings"
            );
            active
        }
    };
    let Some(active) = active else {
        return Ok(None);
    };
    let registry = input.store.load_registry().await?;
    registry.harness(&active.worker)?;
    if let Some(middle) = active.middle.as_deref() {
        registry.harness(middle)?;
    }
    Ok(Some(OrchestrationPlan {
        registry,
        cwd,
        active,
    }))
}

async fn execute_turn(
    session: &mut Session,
    input: &DriverInput,
    turn: crate::turn_queue::QueuedTurn,
    orch_session: &mut Option<OrchestrationSession>,
    last_orch: &mut Option<ActiveOrchestration>,
) -> anyhow::Result<()> {
    let planned = orchestration_plan(input).await;
    let execution = match planned {
        Err(error) => Err(error),
        Ok(Some(plan)) => {
            if last_orch.as_ref() != Some(&plan.active)
                && let Some(old) = mem::take(orch_session)
            {
                old.shutdown().await;
            }
            if orch_session.is_none() {
                *orch_session = Some(OrchestrationSession::default());
            }
            *last_orch = Some(plan.active.clone());
            let Some(orchestration) = orch_session.as_mut() else {
                return Err(anyhow!("orchestration session unavailable"));
            };
            let active_mode = input.shared.desired_mode.lock().await.clone();
            let run = orchestration.run_turn_to_store(
                session,
                OrchestrationConfig {
                    registry: &plan.registry,
                    store: &input.store,
                    local_cwd: &plan.cwd,
                    active: &plan.active,
                    approval_mode: active_mode.as_deref(),
                },
                &turn.text,
                &input.store,
                input.logical_session_id,
                input.broker.clone(),
                turn.cancellation.clone(),
            );
            tokio::pin!(run);
            enum Wait {
                Completed(anyhow::Result<()>),
                Shutdown,
            }
            let selected = tokio::select! {
                biased;
                _ = input.shared.cancellation.cancelled() => Wait::Shutdown,
                result = &mut run => Wait::Completed(result),
            };
            match selected {
                Wait::Completed(result) => result.map(|()| TurnOutcome::Finished),
                Wait::Shutdown => {
                    turn.cancellation.cancel();
                    run.await.map(|()| TurnOutcome::Finished)
                }
            }
        }
        Ok(None) => {
            if let Some(old) = mem::take(orch_session) {
                old.shutdown().await;
                *last_orch = None;
            }
            let update_store = input.store.clone();
            let update_session_id = input.logical_session_id;
            let controls_lock = Arc::clone(&input.shared.controls);
            let prompt_cancellation = turn.cancellation.child_token();
            let prompt = session.prompt_controlled(
                &turn.text,
                Some(&input.broker),
                prompt_cancellation.clone(),
                async move |update| {
                    let kind = update
                        .get("sessionUpdate")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("");
                    let is_text_chunk =
                        matches!(kind, "agent_message_chunk" | "agent_thought_chunk");
                    let is_control = matches!(
                        kind,
                        "available_commands_update"
                            | "current_model_update"
                            | "current_mode_update"
                            | "config_option_update"
                    );
                    if is_text_chunk {
                        update_store
                            .enqueue_text(update_session_id, Event::AgentUpdate { update })
                            .await?;
                    } else {
                        update_store
                            .append(
                                update_session_id,
                                Event::AgentUpdate {
                                    update: update.clone(),
                                },
                            )
                            .await?;
                        if is_control {
                            controls_lock.write().await.apply_session_update(&update);
                        }
                    }
                    Ok(())
                },
            );
            tokio::pin!(prompt);
            let mut writer_failure = input.store.writer_failure_watch(input.logical_session_id);
            let existing_failure = { writer_failure.borrow().clone() };
            if let Some(message) = existing_failure {
                prompt_cancellation.cancel();
                let _ = prompt.await;
                return Err(anyhow!(message));
            }
            enum Wait {
                Completed(anyhow::Result<TurnOutcome>),
                Shutdown,
                WriterFailed(String),
            }
            let selected = tokio::select! {
                biased;
                _ = input.shared.cancellation.cancelled() => Wait::Shutdown,
                changed = writer_failure.changed() => {
                    let message = if changed.is_ok() {
                        writer_failure.borrow().clone().unwrap_or_else(|| "session history write failed".to_owned())
                    } else {
                        "session history writer closed".to_owned()
                    };
                    Wait::WriterFailed(message)
                }
                result = &mut prompt => Wait::Completed(result),
            };
            match selected {
                Wait::Completed(result) => result,
                Wait::Shutdown => {
                    turn.cancellation.cancel();
                    prompt.await
                }
                Wait::WriterFailed(message) => {
                    prompt_cancellation.cancel();
                    let _ = prompt.await;
                    Err(anyhow!(message))
                }
            }
        }
    };

    let (outcome, error) = match execution {
        Ok(_) if turn.cancellation.is_cancelled() => (TurnOutcome::Cancelled, None),
        Ok(outcome) => (outcome, None),
        Err(_) if turn.cancellation.is_cancelled() => (TurnOutcome::Cancelled, None),
        Err(error) => (TurnOutcome::Failed, Some(error)),
    };
    input.queue.finish(turn.id, outcome).await?;
    if let Some(desired) = input.shared.desired_mode.lock().await.clone()
        && session
            .controls()
            .mode_option()
            .and_then(|option| option.current_value_str())
            != Some(desired.as_str())
    {
        let _ = session.set_mode(&desired).await;
    }
    *input.shared.controls.write().await = session.controls().clone();
    if outcome != TurnOutcome::Finished {
        if let Some(orchestration) = mem::take(orch_session) {
            orchestration.shutdown().await;
        }
        *last_orch = None;
    }
    if let Some(error) = error {
        Err(error)
    } else {
        Ok(())
    }
}
