use std::collections::HashSet;
use std::sync::Arc;

use acpc_protocol::orchestration::{
    AssignmentLifecycle, CancelSubagentOutput, DelegateOutput, DelegatedTask,
    MessageSubagentOutput, MessageSubagentStatus, ReviewResolutionOutput, ReviewResolutionStatus,
    ReviewResponse,
};
use serde::Serialize;

use crate::approvals::elicitation_request::decision_reply;
use crate::approvals::permission_request::reply as permission_reply;
use crate::local_events::now_ms;
use crate::local_events::subagent_assignments::{STATUS_RUNNING, SubagentAssignmentRecord};
use crate::orchestration::answer::redact_text;
use crate::orchestration::assignment::AssignmentSpec;
use crate::orchestration::control::{
    ActiveContext, AssignmentEntry, AssignmentLaunch, AssignmentReview, ControlShared,
    ControlState, MAX_CHILDREN, ReviewExpectation, WorkerInvocation, label_beside,
};
use crate::orchestration::review_escalation::{escalate_review, restore_review};
use crate::orchestration::worker_names::normalize_worker;

fn sanitize_task(shared: &ControlShared, task: &str) -> String {
    redact_text(task, &[shared.token.clone(), shared.endpoint().location])
}

fn output(value: impl Serialize) -> Result<String, String> {
    serde_json::to_string(&value).map_err(|_| "failed to encode subagent result".to_owned())
}

mod board_membership;
mod cancel;
mod delegate;
mod delegate_handle;
mod message;
mod resolve;

pub(crate) use cancel::*;
pub(crate) use delegate::*;
pub(crate) use message::*;
pub(crate) use resolve::*;

pub(crate) async fn invoke_batch(
    shared: Arc<ControlShared>,
    actions: Vec<WorkerInvocation>,
) -> Vec<(String, String, bool)> {
    let mut outcomes = Vec::new();
    for action in actions {
        let label = match &action {
            WorkerInvocation::Delegate { tasks } => format!("delegate:{}", tasks.len()),
            WorkerInvocation::Message { handle, .. } => format!("message:{handle}"),
            WorkerInvocation::Cancel { handle } => format!("cancel:{handle}"),
            WorkerInvocation::ResolveReview { ticket, .. } => format!("resolve_review:{ticket}"),
            WorkerInvocation::Research(operation) => operation.action().to_owned(),
            WorkerInvocation::Board(operation) => operation.action().to_owned(),
        };
        match shared.invoke(action).await {
            Ok(text) => outcomes.push((label, text, true)),
            Err(text) => outcomes.push((label, text, false)),
        }
    }
    outcomes
}
