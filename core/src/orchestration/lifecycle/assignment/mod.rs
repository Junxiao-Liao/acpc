use acpc_protocol::orchestration::Tier;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use futures_util::FutureExt;

use acpc_protocol::orchestration::{
    AssignmentOutcomeStatus, SubagentFailureClass, SubagentOutcome,
};

use crate::driver_error::{DriverError, classify_driver_error, enrich_driver_error};
use crate::local_events::subagent_assignments::{
    AssignmentEnding, STATUS_CANCELLED, STATUS_COMPLETED, STATUS_FAILED, STATUS_ORPHANED,
    SubagentAssignmentRecord,
};
use crate::orchestration::answer::{collect_answer, redact_text};
use crate::orchestration::child::ChildSession;
use crate::orchestration::concurrency::WorkClock;
use crate::orchestration::control::{
    ActiveContext, AssignmentLaunch, ControlShared, ParentLink, ParentReviewRouter,
};
use crate::orchestration::fallback::{
    FallbackDirective, error_prompt, parse_fallback, results_prompt,
};
use crate::orchestration::join::{JoinProgress, continuation_prompt};
use crate::orchestration::messages::bounded_report;
use crate::orchestration::projection::{
    ProjectionMeta, ProjectionSender, await_delivery, publish, scoped_with_meta, session_message,
    subagent,
};
use crate::orchestration::worker_names::child_meta;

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
    clock: &WorkClock,
    assignment_token: tokio_util::sync::CancellationToken,
    parent_token: tokio_util::sync::CancellationToken,
) -> (Arc<AtomicBool>, tokio::task::JoinHandle<()>) {
    let hit = Arc::new(AtomicBool::new(false));
    let timeout_hit = Arc::clone(&hit);
    let timeout_token = assignment_token.clone();
    let time_used_up = clock.time_used_up(Duration::from_secs(timeout_secs));
    let task = tokio::spawn(async move {
        tokio::select! {
            _ = time_used_up => {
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

impl StartupFailure {
    fn cancelled() -> Self {
        Self {
            error: anyhow::anyhow!("cancelled before it started"),
            cancelled: true,
        }
    }
}

mod candidate_choice;
mod execute;
mod finalize;
mod launch;
mod open;
mod working_turn;

pub(crate) use candidate_choice::*;
pub(crate) use execute::*;
pub(crate) use finalize::*;
pub(crate) use launch::*;
pub(crate) use open::*;
pub(crate) use working_turn::*;
