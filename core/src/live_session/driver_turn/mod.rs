use std::collections::VecDeque;
use std::mem;
use std::path::PathBuf;

use acpc_protocol::events::Event;
use anyhow::{anyhow, ensure};
use rust_i18n::t;
use tokio::sync::mpsc;

use super::strings::{
    HISTORY_WRITER_CLOSED, INVALID_ORCHESTRATION_SETTINGS, MODE_CHANGE_FAILED,
    ORCHESTRATION_SESSION_UNAVAILABLE, STEERING_CHANNEL_CLOSED,
};
use crate::driver_error::DriverError;
use crate::live_session::driver::{DriverInput, OrchestrationOverride};
use crate::orchestration::{OrchestrationConfig, OrchestrationSession};
use crate::registry::{ActiveOrchestration, Registry, TierMode};
use crate::session::{PromptSteering, Session, SteerOutcome};
use crate::turn_queue::{TurnOutcome, TurnQueue};

mod errors;
mod mode;
mod orchestrated;
mod solo;
mod steering;

pub(super) use mode::follow_lead_update;
use steering::{SteeringFlow, TurnWaitContext, wait_orchestrated, wait_solo};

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
            Box::pin(orchestrated::execute_orchestrated_turn(
                session,
                input,
                &turn,
                plan,
                orch_session,
                last_orch,
            ))
            .await
        }
        Ok(None) => {
            Box::pin(solo::execute_solo_turn(
                session,
                input,
                &turn,
                orch_session,
                last_orch,
            ))
            .await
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
    let fatal_error = error.as_ref().is_some_and(errors::is_fatal_driver_error);
    if !fatal_error {
        mode::apply_deferred_mode(session, input).await;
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
