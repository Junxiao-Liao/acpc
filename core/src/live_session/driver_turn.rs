use std::collections::VecDeque;
use std::mem;
use std::path::PathBuf;
use std::sync::Arc;

use acpc_protocol::events::Event;
use anyhow::{anyhow, ensure};
use rust_i18n::t;
use tokio::sync::mpsc;

use super::strings::{
    HISTORY_WRITER_CLOSED, INVALID_ORCHESTRATION_SETTINGS, ORCHESTRATION_SESSION_UNAVAILABLE,
    MODE_CHANGE_FAILED, STEERING_CHANNEL_CLOSED,
};
use crate::driver_error::DriverError;
use crate::live_session::driver::{DriverInput, OrchestrationOverride};
use crate::orchestration::{OrchestrationConfig, OrchestrationSession};
use crate::registry::{ActiveOrchestration, Registry, TierMode};
use crate::session::{PromptSteering, Session, SteerOutcome};
use crate::turn_queue::{TurnOutcome, TurnQueue};

pub(super) struct OrchestrationPlan {
    registry: Registry,
    cwd: PathBuf,
    pub(super) active: ActiveOrchestration,
}

pub(super) async fn orchestration_plan(
    input: &DriverInput,
) -> anyhow::Result<Option<OrchestrationPlan>> {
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
                t!(INVALID_ORCHESTRATION_SETTINGS).to_string()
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

pub(super) async fn execute_turn(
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
                return Err(anyhow!(t!(ORCHESTRATION_SESSION_UNAVAILABLE).to_string()));
            };
            let active_mode = input.shared.desired_mode.lock().await.clone();
            let steering_supported = session.negotiated.capabilities.supports_mid_turn_input();
            let (steer_request_tx, steer_request_rx) = mpsc::unbounded_channel();
            let (steer_outcome_tx, mut steer_outcome_rx) = mpsc::unbounded_channel();
            let mut steering_state = PromptSteering::new(steer_request_rx, steer_outcome_tx);
            let prompt_cancellation = turn.cancellation.child_token();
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
                prompt_cancellation.clone(),
                steering_supported.then_some(&mut steering_state),
            );
            tokio::pin!(run);
            let mut writer_failure = input.store.writer_failure_watch(input.logical_session_id);
            if let Some(message) = input
                .store
                .writer_fatal_error(input.logical_session_id)
                .await
            {
                prompt_cancellation.cancel();
                let _ = run.await;
                return Err(DriverError::history_write_failed(message));
            }
            enum Wait {
                Completed(anyhow::Result<()>),
                Shutdown,
                WriterFailed(String),
                WriterRecovered,
                NewInput,
                Steering(Option<SteerOutcome>),
            }
            let mut steering_forwarded = VecDeque::<String>::new();
            let mut interrupting = false;
            loop {
                let selected = tokio::select! {
                    biased;
                    _ = input.shared.cancellation.cancelled() => Wait::Shutdown,
                    changed = writer_failure.changed() => {
                        if changed.is_err() {
                            Wait::WriterFailed(t!(HISTORY_WRITER_CLOSED).to_string())
                        } else if let Some(message) = writer_failure.borrow().clone() {
                            Wait::WriterFailed(message)
                        } else {
                            Wait::WriterRecovered
                        }
                    }
                    result = &mut run => Wait::Completed(result),
                    _ = input.shared.notify.notified() => Wait::NewInput,
                    outcome = steer_outcome_rx.recv(), if steering_supported => Wait::Steering(outcome),
                };
                match selected {
                    Wait::Completed(result) => break result.map(|()| TurnOutcome::Finished),
                    Wait::Shutdown => {
                        turn.cancellation.cancel();
                        break run.await.map(|()| TurnOutcome::Finished);
                    }
                    Wait::WriterFailed(message) => {
                        prompt_cancellation.cancel();
                        let _ = run.await;
                        break Err(DriverError::history_write_failed(message));
                    }
                    Wait::WriterRecovered => {}
                    Wait::NewInput => {
                        if interrupting || turn.cancellation.is_cancelled() {
                            continue;
                        }
                        if steering_supported {
                            if let Err(error) = forward_waiting_steers(
                                &input.queue,
                                &mut steering_forwarded,
                                &steer_request_tx,
                            )
                            .await
                            {
                                break Err(error);
                            }
                        } else {
                            if input.queue.waiting_front().await.is_none() {
                                continue;
                            }
                            match input.queue.cancel_active(turn.id).await {
                                Ok(true) => interrupting = true,
                                Ok(false) => {}
                                Err(error) => break Err(error),
                            }
                        }
                    }
                    Wait::Steering(Some(SteerOutcome::Accepted(text))) => {
                        remove_forwarded_steer(&mut steering_forwarded, &text);
                        if interrupting || turn.cancellation.is_cancelled() {
                            continue;
                        }
                        if let Err(error) = input.queue.promote_waiting_front(turn.id, &text).await
                        {
                            break Err(error);
                        }
                        if let Err(error) = forward_waiting_steers(
                            &input.queue,
                            &mut steering_forwarded,
                            &steer_request_tx,
                        )
                        .await
                        {
                            break Err(error);
                        }
                    }
                    Wait::Steering(Some(SteerOutcome::Idle(_text))) => {}
                    Wait::Steering(Some(SteerOutcome::Rejected(_text))) => {
                        if !interrupting && !turn.cancellation.is_cancelled() {
                            match input.queue.cancel_active(turn.id).await {
                                Ok(true) => interrupting = true,
                                Ok(false) => {}
                                Err(error) => break Err(error),
                            }
                        }
                    }
                    Wait::Steering(None) => {}
                }
            }
        }
        Ok(None) => {
            if let Some(old) = mem::take(orch_session) {
                old.shutdown().await;
                *last_orch = None;
            }
            session.detach_delegation();
            let update_store = input.store.clone();
            let update_session_id = input.logical_session_id;
            let controls_lock = Arc::clone(&input.shared.controls);
            let prompt_cancellation = turn.cancellation.child_token();
            let steering_supported = session.negotiated.capabilities.supports_mid_turn_input();
            let (steer_request_tx, mut steer_request_rx) = mpsc::unbounded_channel();
            let (steer_outcome_tx, mut steer_outcome_rx) = mpsc::unbounded_channel();
            let prompt = session.prompt_controlled_with_steering(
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
                            let mut controls = controls_lock.write().await;
                            controls.apply_session_update(&update);
                            drop(controls);
                        }
                    }
                    Ok(())
                },
                steering_supported.then_some(&mut steer_request_rx),
                steering_supported.then_some(steer_outcome_tx),
            );
            tokio::pin!(prompt);
            let mut writer_failure = input.store.writer_failure_watch(input.logical_session_id);
            if let Some(message) = input
                .store
                .writer_fatal_error(input.logical_session_id)
                .await
            {
                prompt_cancellation.cancel();
                let _ = prompt.await;
                return Err(DriverError::history_write_failed(message));
            }
            enum Wait {
                Completed(anyhow::Result<TurnOutcome>),
                Shutdown,
                WriterFailed(String),
                WriterRecovered,
                NewInput,
                Steering(Option<SteerOutcome>),
            }
            let mut steering_forwarded = VecDeque::<String>::new();
            let mut interrupting = false;
            loop {
                let selected = tokio::select! {
                    biased;
                    _ = input.shared.cancellation.cancelled() => Wait::Shutdown,
                    changed = writer_failure.changed() => {
                        if changed.is_err() {
                            Wait::WriterFailed(t!(HISTORY_WRITER_CLOSED).to_string())
                        } else if let Some(message) = writer_failure.borrow().clone() {
                            Wait::WriterFailed(message)
                        } else {
                            Wait::WriterRecovered
                        }
                    }
                    result = &mut prompt => Wait::Completed(result),
                    _ = input.shared.notify.notified() => Wait::NewInput,
                    outcome = steer_outcome_rx.recv(), if steering_supported => Wait::Steering(outcome),
                };
                match selected {
                    Wait::Completed(result) => break result,
                    Wait::Shutdown => {
                        turn.cancellation.cancel();
                        break prompt.await;
                    }
                    Wait::WriterFailed(message) => {
                        prompt_cancellation.cancel();
                        let _ = prompt.await;
                        break Err(DriverError::history_write_failed(message));
                    }
                    Wait::WriterRecovered => {}
                    Wait::NewInput => {
                        if turn.cancellation.is_cancelled() {
                            continue;
                        }
                        if steering_supported {
                            if let Err(error) = forward_waiting_steers(
                                &input.queue,
                                &mut steering_forwarded,
                                &steer_request_tx,
                            )
                            .await
                            {
                                break Err(error);
                            }
                        } else {
                            if input.queue.waiting_front().await.is_none() {
                                continue;
                            }
                            match input.queue.cancel_active(turn.id).await {
                                Ok(true) => interrupting = true,
                                Ok(false) => {}
                                Err(error) => break Err(error),
                            }
                        }
                    }
                    Wait::Steering(Some(SteerOutcome::Accepted(text))) => {
                        remove_forwarded_steer(&mut steering_forwarded, &text);
                        if interrupting || turn.cancellation.is_cancelled() {
                            continue;
                        }
                        input.queue.promote_waiting_front(turn.id, &text).await?;
                        forward_waiting_steers(
                            &input.queue,
                            &mut steering_forwarded,
                            &steer_request_tx,
                        )
                        .await?;
                    }
                    Wait::Steering(Some(SteerOutcome::Idle(_text))) => {}
                    Wait::Steering(Some(SteerOutcome::Rejected(_text))) => {
                        if !interrupting && !turn.cancellation.is_cancelled() {
                            match input.queue.cancel_active(turn.id).await {
                                Ok(true) => interrupting = true,
                                Ok(false) => {}
                                Err(error) => break Err(error),
                            }
                        }
                    }
                    Wait::Steering(None) => {}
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
    let failure_reason = error.as_ref().map(|err| format!("{err:#}"));
    input
        .queue
        .finish_with_reason(turn.id, outcome, failure_reason)
        .await?;
    let fatal_error = error.as_ref().is_some_and(is_fatal_driver_error);
    if !fatal_error {
        let pending_mode = {
            let mut pending = input.shared.desired_mode_pending.lock().await;
            if *pending {
                *pending = false;
                input.shared.desired_mode.lock().await.clone()
            } else {
                None
            }
        };
        if let Some(desired) = pending_mode {
            match session.set_mode(&desired).await {
                Ok(resolved) => {
                    *input.shared.desired_mode.lock().await = Some(resolved.clone());
                    input
                        .broker
                        .set_policy(session.controls().classify_mode(&resolved))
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
                Err(mode_error) => {
                    crate::diagnostics::log_error(
                        "live_session",
                        "mode_change_failed",
                        format!("deferred mode change failed: {mode_error:#}"),
                        crate::diagnostics::LogFields::new()
                            .session(input.logical_session_id.to_string()),
                    );
                    let actual = session.approval_policy().map(str::to_owned).or_else(|| {
                        session
                            .controls()
                            .mode_option()
                            .and_then(|option| option.current_value_str().map(str::to_owned))
                    });
                    if let Some(actual) = actual {
                        *input.shared.desired_mode.lock().await = Some(actual.clone());
                        input
                            .broker
                            .set_policy(session.controls().classify_mode(&actual))
                            .await;
                        let _ = input
                            .store
                            .append(
                                input.logical_session_id,
                                Event::AgentUpdate {
                                    update: serde_json::json!({
                                        "sessionUpdate": "current_mode_update",
                                        "currentModeId": actual,
                                    }),
                                },
                            )
                            .await;
                    } else {
                        *input.shared.desired_mode.lock().await = None;
                    }
                    let _ = input
                        .store
                        .append(
                            input.logical_session_id,
                            Event::AgentUpdate {
                                update: serde_json::json!({
                                    "sessionUpdate": "session_notice",
                                    "message": t!(
                                        MODE_CHANGE_FAILED,
                                        error = mode_error
                                    )
                                    .to_string(),
                                }),
                            },
                        )
                        .await;
                }
            }
        }
    }
    *input.shared.controls.write().await = session.controls().clone();
    if outcome != TurnOutcome::Finished {
        if let Some(orchestration) = mem::take(orch_session) {
            orchestration.shutdown().await;
        }
        *last_orch = None;
    }
    if let Some(error) = error
        && fatal_error
    {
        Err(error)
    } else {
        Ok(())
    }
}

async fn forward_waiting_steers(
    queue: &TurnQueue,
    forwarded: &mut VecDeque<String>,
    sender: &mpsc::UnboundedSender<String>,
) -> anyhow::Result<()> {
    let waiting = queue.waiting_texts().await;
    for text in waiting.into_iter().skip(forwarded.len()) {
        sender
            .send(text.clone())
            .map_err(|_| anyhow!(t!(STEERING_CHANNEL_CLOSED).to_string()))?;
        forwarded.push_back(text);
    }
    Ok(())
}

fn remove_forwarded_steer(forwarded: &mut VecDeque<String>, text: &str) {
    if forwarded.front().is_some_and(|front| front == text) {
        forwarded.pop_front();
        return;
    }
    if let Some(index) = forwarded.iter().position(|candidate| candidate == text) {
        forwarded.remove(index);
    }
}

fn is_fatal_driver_error(error: &anyhow::Error) -> bool {
    crate::driver_error::is_fatal_driver_error(error)
}
