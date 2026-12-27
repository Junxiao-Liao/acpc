use std::path::Path;

use acpc_protocol::orchestration::ResearchRequest;

use super::{
    DriverInput, Session, TurnOutcome, TurnWaitContext, anyhow, orchestration_plan, t,
    wait_for_outcome,
};
use crate::live_session::strings::RESEARCH_NEEDS_LOCAL_SESSION;
use crate::orchestration::DIRECTORY_ELSEWHERE;
use crate::research::{ResearchTurn, research_lead, run_research, turn_outcome};
use crate::turn_queue::QueuedTurn;

pub(super) async fn execute_research_turn(
    session: &Session,
    input: &DriverInput,
    turn: &QueuedTurn,
    request: &ResearchRequest,
) -> anyhow::Result<TurnOutcome> {
    let elsewhere = input.elsewhere.clone();
    let directory_elsewhere = elsewhere.as_ref().map(|_| Path::new(DIRECTORY_ELSEWHERE));
    let local_cwd = input
        .local_cwd
        .as_deref()
        .or(directory_elsewhere)
        .ok_or_else(|| anyhow!(t!(RESEARCH_NEEDS_LOCAL_SESSION).to_string()))?;
    let tiers = orchestration_plan(input).await?.map(|plan| plan.active);
    let registry = input.store.load_registry().await?;
    let binding = input.store.latest_binding(input.logical_session_id).await?;
    let harness_id = elsewhere
        .as_ref()
        .map_or(binding.harness_id.as_str(), |agents| agents.harness_id());
    let lead = research_lead(session, harness_id);
    let prompt_cancellation = turn.cancellation.child();
    let store = input.store.clone();
    let logical_session_id = input.logical_session_id;
    let run = async {
        let result = Box::pin(run_research(
            ResearchTurn {
                registry: &registry,
                store: &input.store,
                local_cwd,
                logical_session_id: input.logical_session_id,
                turn_id: turn.id,
                request,
                question: &turn.text,
                tiers,
                lead,
                broker: Some(input.broker.clone()),
                cancellation: prompt_cancellation.clone(),
                queue: Some(&input.queue),
                elsewhere,
            },
            async move |event| store.enqueue_update(logical_session_id, event).await,
        ))
        .await;
        match turn_outcome(&result) {
            (TurnOutcome::Failed, reason) => {
                result?;
                Err(anyhow!(reason.unwrap_or_default()))
            }
            (outcome, _) => Ok(outcome),
        }
    };
    tokio::pin!(run);
    wait_for_outcome(
        run,
        TurnWaitContext {
            input,
            turn,
            prompt_cancellation: prompt_cancellation.clone(),
            steering: None,
        },
    )
    .await
}
