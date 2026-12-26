use acpc_protocol::orchestration::Tier;
use std::sync::atomic::Ordering;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use futures_util::FutureExt;
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;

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
use crate::orchestration::control::{
    ActiveContext, AssignmentLaunch, ControlShared, ParentLink, ParentReviewRouter,
};
use crate::orchestration::fallback::{
    FallbackDirective, UnreadableDelegations, error_prompt, parse_fallback, results_prompt,
    text_beside_operations,
};
use crate::orchestration::join::{JoinProgress, continuation_prompt};
use crate::orchestration::messages::bounded_report;
use crate::orchestration::projection::{
    ProjectionMeta, ProjectionSender, await_delivery, publish, scoped_with_meta, session_message,
    subagent,
};
use crate::orchestration::worker_names::child_meta;

const NO_SIGN_OF_LIFE_MINUTES: u64 = 60;

pub(crate) struct AssignmentSpec {
    pub handle: String,
    pub worker: String,
    pub spawn_seq: u64,
    pub task: String,
    pub resume_record: Option<SubagentAssignmentRecord>,
    pub native_resume: bool,
    pub timeout_secs: u64,
}

struct TimeLimits {
    hit: Arc<OnceLock<String>>,
    assignment_token: CancellationToken,
    parent_token: CancellationToken,
    watches: JoinSet<()>,
}

impl TimeLimits {
    fn new(assignment_token: CancellationToken, parent_token: CancellationToken) -> Self {
        Self {
            hit: Arc::new(OnceLock::new()),
            assignment_token,
            parent_token,
            watches: JoinSet::new(),
        }
    }

    fn end_assignment_after(
        &mut self,
        time_used_up: impl Future<Output = ()> + Send + 'static,
        report: String,
    ) {
        let hit = Arc::clone(&self.hit);
        let assignment_token = self.assignment_token.clone();
        let parent_token = self.parent_token.clone();
        self.watches.spawn(async move {
            tokio::select! {
                _ = time_used_up => {
                    let _ = hit.set(report);
                    assignment_token.cancel();
                }
                _ = assignment_token.cancelled() => {}
                _ = parent_token.cancelled() => {}
            }
        });
    }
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
mod failure;
mod finalize;
mod launch;
mod open;
mod working_turn;

pub(crate) use candidate_choice::*;
pub(crate) use execute::*;
pub(crate) use failure::*;
pub(crate) use finalize::*;
pub(crate) use launch::*;
pub(crate) use open::*;
pub(crate) use working_turn::*;
