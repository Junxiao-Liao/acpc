use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use futures_util::FutureExt;

use acpc_protocol::orchestration::{
    AssignmentOutcomeStatus, SubagentFailureClass, SubagentOutcome,
};

use crate::driver_error::{DriverError, classify_driver_error, enrich_driver_error};
use crate::local_events::subagent_assignments::{
    STATUS_CANCELLED, STATUS_COMPLETED, STATUS_FAILED, STATUS_ORPHANED, SubagentAssignmentRecord,
};
use crate::orchestration::answer::{collect_answer, redact_text};
use crate::orchestration::child::ChildSession;
use crate::orchestration::control::{
    ActiveContext, AssignmentLaunch, ControlShared, ParentLink, ParentReviewRouter,
};
use crate::orchestration::fallback::{
    FallbackDirective, error_prompt, parse_fallback, results_prompt,
};
use crate::orchestration::join::{JoinProgress, continuation_prompt};
use crate::orchestration::messages::bounded_report;
use crate::orchestration::policy::OrchestrationTier;
use crate::orchestration::projection::{
    ProjectionMeta, ProjectionSender, await_delivery, publish, scoped_with_meta, session_message,
    subagent,
};
use crate::orchestration::worker_names::child_meta;
use crate::tier_preferences::{protocol_tier, resolve_tier_model};

const MAX_CHILD_FALLBACK_ROUNDS: usize = 12;

pub(crate) struct AssignmentSpec {
    pub handle: String,
    pub worker: String,
    pub spawn_seq: u64,
    pub task: String,
    pub resume_record: Option<SubagentAssignmentRecord>,
    pub native_resume: bool,
    pub timeout_secs: u64,
}

pub(crate) fn start_timeout_watch(
    timeout_secs: u64,
    assignment_token: tokio_util::sync::CancellationToken,
    parent_token: tokio_util::sync::CancellationToken,
) -> (Arc<AtomicBool>, tokio::task::JoinHandle<()>) {
    let hit = Arc::new(AtomicBool::new(false));
    let timeout_hit = Arc::clone(&hit);
    let timeout_token = assignment_token.clone();
    let task = tokio::spawn(async move {
        tokio::select! {
            _ = tokio::time::sleep(Duration::from_secs(timeout_secs)) => {
                timeout_hit.store(true, Ordering::SeqCst);
                timeout_token.cancel();
            }
            _ = assignment_token.cancelled() => {}
            _ = parent_token.cancelled() => {}
        }
    });
    (hit, task)
}

pub(crate) struct OpenedAssignment {
    pub child: ChildSession,
    pub model_id: Option<String>,
    pub effort: Option<String>,
    pub native_session_id: Option<String>,
}

pub(crate) struct StartupFailure {
    pub error: anyhow::Error,
    pub cancelled: bool,
}

mod execute;
mod finalize;
mod open;

pub(crate) use execute::*;
pub(crate) use finalize::*;
pub(crate) use open::*;

pub(crate) async fn resolve_downstream_assignment(active: &ActiveContext) -> AssignmentLaunch {
    let (harness, configured_model, explicit, tier) = if active.tier == OrchestrationTier::Lead
        && let Some(middle) = active.config.active.middle.as_deref()
    {
        (
            middle.to_owned(),
            active.config.active.middle_model.clone(),
            active.config.active.middle_model_override,
            OrchestrationTier::Middle,
        )
    } else {
        (
            active.config.active.worker.clone(),
            active.config.active.worker_model.clone(),
            active.config.active.worker_model_override,
            OrchestrationTier::Worker,
        )
    };
    if let Ok(registered) = active.config.registry.harness(&harness) {
        let explicit_model = if explicit {
            configured_model.as_deref()
        } else {
            None
        };
        let resolved = resolve_tier_model(
            &active.config.store,
            registered,
            &harness,
            protocol_tier(tier),
            explicit_model,
            configured_model.as_deref(),
        )
        .await;
        return AssignmentLaunch {
            harness_id: harness,
            model_id: resolved.model_id,
            effort: resolved.effort,
            tier,
        };
    }
    AssignmentLaunch {
        harness_id: harness,
        model_id: configured_model,
        effort: None,
        tier,
    }
}
