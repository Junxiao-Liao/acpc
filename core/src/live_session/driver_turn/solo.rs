use super::{
    ActiveOrchestration, DriverInput, Event, OrchestrationSession, Session, SteeringFlow,
    TurnOutcome, TurnSteering, TurnWaitContext, follow_lead_update, mem, mpsc, wait_for_outcome,
};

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
    let store = input.store.clone();
    let logical_session_id = input.logical_session_id;
    let shared = input.shared.clone();
    let broker = input.broker.clone();
    let prompt_cancellation = turn.cancellation.child_token();
    let steering_supported = session.negotiated.capabilities.supports_mid_turn_input();
    let (steer_request_tx, mut steer_request_rx) = mpsc::unbounded_channel();
    let (steer_outcome_tx, steer_outcome_rx) = mpsc::unbounded_channel();
    let prompt = session.prompt_controlled_with_steering(
        &turn.text,
        Some(&input.broker),
        prompt_cancellation.clone(),
        async move |update| {
            for update in follow_lead_update(&shared, &broker, update).await {
                store
                    .enqueue_update(logical_session_id, Event::AgentUpdate { update })
                    .await?;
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
        steering: Some(TurnSteering {
            supported: steering_supported,
            outcomes: steer_outcome_rx,
            flow: SteeringFlow::new(&input.queue, steer_request_tx),
        }),
    };
    wait_for_outcome(prompt, context).await
}
