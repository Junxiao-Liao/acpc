use std::collections::VecDeque;
use std::mem;
use std::path::PathBuf;

use acpc_protocol::events::Event;
use anyhow::{anyhow, ensure};
use rust_i18n::t;
use tokio::sync::mpsc;

use super::strings::{
    ACTION_MODE, CHANGE_FAILED, HISTORY_WRITER_CLOSED, INVALID_ORCHESTRATION_SETTINGS,
    ORCHESTRATION_SESSION_UNAVAILABLE, STEERING_CHANNEL_CLOSED,
};
use crate::failure::harness_was_lost;
use crate::failure::{Failure, harness_must_start_again, history_write_failed};
use crate::handoff::{MessageToSend, prompt_with_owed_context};
use crate::live_session::driver::{DriverInput, OrchestrationOverride};
use crate::orchestration::{OrchestrationConfig, OrchestrationSession, swarm_task};
use crate::registry::{ActiveOrchestration, Registry, TierMode};
use crate::session::{PromptSteering, Session, SteerOutcome};
use crate::turn_queue::{QueuedTurn, TurnOutcome, TurnQueue};

pub(super) mod mode;
mod orchestrated;
mod research;
mod solo;
mod steering;

pub(super) use mode::{ModeOwner, follow_lead_update};
use steering::{SteeringFlow, TurnSteering, TurnWaitContext, wait_for_outcome, wait_orchestrated};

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
    let active = active.with_registered_harnesses(&registry)?;
    Ok(Some(OrchestrationPlan {
        registry,
        cwd,
        active,
    }))
}

pub(super) async fn execute_turn(
    session: &mut Session,
    input: &DriverInput,
    turn: QueuedTurn,
    orch_session: &mut Option<OrchestrationSession>,
    last_orch: &mut Option<ActiveOrchestration>,
) -> anyhow::Result<()> {
    let execution = match &turn.research {
        Some(request) => {
            Box::pin(research::execute_research_turn(
                session, input, &turn, request,
            ))
            .await
        }
        None => execute_lead_turn(session, input, &turn, orch_session, last_orch).await,
    };

    let (outcome, error) = match execution {
        Ok(_) if turn.cancellation.is_cancelled() => (TurnOutcome::Cancelled, None),
        Ok(outcome) => (outcome, None),
        Err(error) if turn.cancellation.is_cancelled() => {
            let lost = input.local_cwd.is_some() && harness_was_lost(&error);
            (TurnOutcome::Cancelled, lost.then_some(error))
        }
        Err(error) => (TurnOutcome::Failed, Some(error)),
    };
    let failure_reason = error
        .as_ref()
        .filter(|_| outcome == TurnOutcome::Failed)
        .map(|err| format!("{err:#}"));
    input
        .queue
        .finish_with_reason(turn.id, outcome, failure_reason)
        .await?;
    let fatal_error = error
        .as_ref()
        .is_some_and(|error| harness_must_start_again(error) || history_write_failed(error));
    *input.shared.controls.write().await = session.controls().clone();
    if outcome != TurnOutcome::Finished && turn.research.is_none() {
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

async fn execute_lead_turn(
    session: &mut Session,
    input: &DriverInput,
    turn: &QueuedTurn,
    orch_session: &mut Option<OrchestrationSession>,
    last_orch: &mut Option<ActiveOrchestration>,
) -> anyhow::Result<TurnOutcome> {
    let plan = orchestration_plan(input).await?;
    let swarm = swarm_task(&turn.text, plan.is_some())?;
    let message = MessageToSend {
        store: &input.store,
        logical_session_id: input.logical_session_id,
        turn_id: Some(turn.id),
        local_cwd: input.local_cwd.as_deref(),
        text: swarm.as_deref().unwrap_or(&turn.text),
    };
    let text = Box::pin(prompt_with_owed_context(session, message)).await?;
    let turn = QueuedTurn {
        text,
        ..turn.clone()
    };
    match plan {
        Some(plan) => {
            Box::pin(orchestrated::execute_orchestrated_turn(
                session,
                input,
                &turn,
                (plan, swarm.is_some()),
                orch_session,
                last_orch,
            ))
            .await
        }
        None => {
            Box::pin(solo::execute_solo_turn(
                session,
                input,
                &turn,
                orch_session,
                last_orch,
            ))
            .await
        }
    }
}
