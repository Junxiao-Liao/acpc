use super::{Session, DriverInput, OrchestrationSession, ActiveOrchestration, TurnOutcome, mem, Arc, mpsc, Event, TurnWaitContext, SteeringFlow, wait_solo};

pub(super) async fn execute_solo_turn(
    session: &mut Session,
    input: &DriverInput,
    turn: &crate::turn_queue::QueuedTurn,
    orch_session: &mut Option<OrchestrationSession>,
    last_orch: &mut Option<ActiveOrchestration>,
) -> anyhow::Result<TurnOutcome> {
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
            let (steer_outcome_tx, steer_outcome_rx) = mpsc::unbounded_channel();
            let prompt = session.prompt_controlled_with_steering(
                &turn.text,
                Some(&input.broker),
                prompt_cancellation.clone(),
                async move |update| {
                    let kind = update
                        .get("sessionUpdate")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("");
                    let is_control = matches!(
                        kind,
                        "available_commands_update"
                            | "current_model_update"
                            | "current_mode_update"
                            | "config_option_update"
                    );
                    let control_update = is_control.then(|| update.clone());
                    update_store
                        .enqueue_update(update_session_id, Event::AgentUpdate { update })
                        .await?;
                    if let Some(update) = control_update {
                        let mut controls = controls_lock.write().await;
                        controls.apply_session_update(&update);
                        drop(controls);
                    }
                    Ok(())
                },
                steering_supported.then_some(crate::session::SteeringChannels {
                    rx: &mut steer_request_rx,
                    tx: steer_outcome_tx,
                }),
            );
            tokio::pin!(prompt);
            let context = TurnWaitContext {
                input,
                turn,
                prompt_cancellation,
                steering_supported,
                steer_outcome_rx,
                steering: SteeringFlow::new(&input.queue, steer_request_tx),
            };
            wait_solo(prompt, context).await

}
