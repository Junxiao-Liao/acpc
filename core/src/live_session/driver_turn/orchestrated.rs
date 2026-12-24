use super::{anyhow, t, Session, DriverInput, OrchestrationPlan, OrchestrationSession, ActiveOrchestration, TurnOutcome, mem, ORCHESTRATION_SESSION_UNAVAILABLE, mpsc, PromptSteering, OrchestrationConfig, Arc, TurnWaitContext, SteeringFlow, wait_orchestrated};

pub(super) async fn execute_orchestrated_turn(
    session: &mut Session,
    input: &DriverInput,
    turn: &crate::turn_queue::QueuedTurn,
    plan: OrchestrationPlan,
    orch_session: &mut Option<OrchestrationSession>,
    last_orch: &mut Option<ActiveOrchestration>,
) -> anyhow::Result<TurnOutcome> {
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
            let (steer_outcome_tx, steer_outcome_rx) = mpsc::unbounded_channel();
            let mut steering_state = PromptSteering::new(steer_request_rx, steer_outcome_tx);
            let prompt_cancellation = turn.cancellation.child_token();
            let run = orchestration.run_turn_to_store(
                session,
                crate::orchestration::driver::StoreTurnRequest {
                    config: OrchestrationConfig {
                        registry: &plan.registry,
                        store: &input.store,
                        local_cwd: &plan.cwd,
                        active: &plan.active,
                        approval_mode: active_mode.as_deref(),
                    },
                    text: &turn.text,
                    store: &input.store,
                    logical_session_id: input.logical_session_id,
                    broker: input.broker.clone(),
                    cancellation: prompt_cancellation.clone(),
                    steering: steering_supported.then_some(&mut steering_state),
                    shared_controls: Arc::clone(&input.shared.controls),
                },
            );
            tokio::pin!(run);
            let context = TurnWaitContext {
                input,
                turn,
                prompt_cancellation,
                steering_supported,
                steer_outcome_rx,
                steering: SteeringFlow::new(&input.queue, steer_request_tx),
            };
            wait_orchestrated(run, context).await

}
