use std::sync::Arc;

use tokio_util::sync::CancellationToken;

use super::{
    ActiveOrchestration, DriverInput, ORCHESTRATION_SESSION_UNAVAILABLE, OrchestrationConfig,
    OrchestrationPlan, OrchestrationSession, PromptSteering, Session, SteeringFlow, TurnOutcome,
    TurnSteering, TurnWaitContext, anyhow, follow_lead_update, mem, mpsc, t, wait_orchestrated,
};
use crate::research::{AddedText, take_from_events};

pub(super) async fn execute_orchestrated_turn(
    session: &mut Session,
    input: &DriverInput,
    turn: &crate::turn_queue::QueuedTurn,
    (plan, swarm): (OrchestrationPlan, bool),
    orch_session: &mut Option<OrchestrationSession>,
    last_orch: &mut Option<ActiveOrchestration>,
) -> anyhow::Result<TurnOutcome> {
    if last_orch.as_ref() != Some(&plan.active)
        && let Some(old) = mem::take(orch_session)
    {
        old.shutdown().await;
    }
    if orch_session.is_none() {
        *orch_session = Some(OrchestrationSession::with_boards(input.boards.clone()));
    }
    *last_orch = Some(plan.active.clone());
    let Some(orchestration) = orch_session.as_mut() else {
        return Err(anyhow!(t!(ORCHESTRATION_SESSION_UNAVAILABLE).to_string()));
    };
    let control = orchestration.ensure_control(session).await?;
    let control_shared = control.shared();
    let steering_supported = session.negotiated.capabilities.supports_mid_turn_input();
    let added_text = Arc::new(AddedText::new_orchestration());
    let queue_events = input.queue.subscribe();
    let (steer_request_tx, steer_request_rx) = mpsc::unbounded_channel();
    let (steer_outcome_tx, steer_outcome_rx) = mpsc::unbounded_channel();
    let shared = input.shared.clone();
    let broker = input.broker.clone();
    let mut steering_state = PromptSteering::new(steer_request_rx, steer_outcome_tx);
    let prompt_cancellation = turn.cancellation.child();
    let over = CancellationToken::new();
    let run = async {
        let run = orchestration.run_turn_to_store(
            session,
            crate::orchestration::driver::StoreTurnRequest {
                config: OrchestrationConfig {
                    registry: &plan.registry,
                    store: &input.store,
                    local_cwd: &plan.cwd,
                    active: &plan.active,
                },
                text: &turn.text,
                store: &input.store,
                logical_session_id: input.logical_session_id,
                broker: input.broker.clone(),
                cancellation: prompt_cancellation.clone(),
                added_text: Arc::clone(&added_text),
                swarm,
                steering: steering_supported.then_some(&mut steering_state),
            },
            async move |update| follow_lead_update(&shared, &broker, update).await,
        );
        tokio::pin!(run);
        let context = TurnWaitContext {
            input,
            turn,
            prompt_cancellation,
            steering: steering_supported.then(|| TurnSteering {
                supported: true,
                outcomes: steer_outcome_rx,
                flow: SteeringFlow::with_added_text(
                    &input.queue,
                    steer_request_tx,
                    Arc::clone(&added_text),
                    Arc::clone(&control_shared),
                ),
            }),
        };
        let outcome = wait_orchestrated(run, context).await;
        over.cancel();
        outcome
    };
    let taking_text = async {
        if !steering_supported {
            take_from_events(
                &input.queue,
                queue_events,
                turn.id,
                &added_text,
                Some(&control_shared),
                &over,
            )
            .await;
        }
    };
    let (outcome, ()) = tokio::join!(run, taking_text);
    outcome
}
