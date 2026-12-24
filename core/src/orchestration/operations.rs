use std::sync::Arc;

use acpc_protocol::orchestration::{
    AssignmentLifecycle, CancelSubagentOutput, CancelSubagentStatus, DelegateOutput, DelegatedTask,
    ReviewResolutionOutput, ReviewResolutionStatus, ReviewResponse,
};
use serde::Serialize;

use crate::approvals::elicitation_request::decision_reply;
use crate::approvals::permission_request::reply as permission_reply;
use crate::orchestration::answer::redact_text;
use crate::orchestration::control::{
    ActiveContext, AssignmentEntry, ControlShared, MAX_CHILDREN, MAX_MAILBOX_RESULTS,
    ReviewExpectation, WorkerInvocation,
};
use crate::orchestration::review_escalation::{escalate_review, restore_review};
use crate::orchestration::worker_names::normalize_worker;

fn sanitize_task(shared: &ControlShared, task: String) -> String {
    redact_text(
        &task,
        &[shared.token.clone(), shared.endpoint().location.clone()],
    )
}

fn output(value: impl Serialize) -> Result<String, String> {
    serde_json::to_string(&value).map_err(|_| "failed to encode subagent result".to_owned())
}

pub(super) async fn delegate_subagents(
    shared: Arc<ControlShared>,
    active: ActiveContext,
    tasks: Vec<DelegatedTask>,
) -> Result<String, String> {
    if active.sender.cancellation.is_cancelled() {
        return Err("orchestration turn cancelled".to_owned());
    }
    if tasks.is_empty() || tasks.len() > acpc_protocol::orchestration::DELEGATION_BATCH_LIMIT {
        return Err(
            "provide either 'task' (single) or 'tasks' (non-empty array), not both".to_owned(),
        );
    }
    let mut prepared = Vec::with_capacity(tasks.len());
    for item in tasks {
        let task = sanitize_task(&shared, item.task);
        if task.trim().is_empty() {
            return Err("task must be a non-empty string".to_owned());
        }
        if task.len() > acpc_protocol::orchestration::DELEGATION_TASK_LIMIT_BYTES {
            return Err(format!(
                "task exceeds {}-byte limit (got {} bytes); split into smaller assignments or pass file paths instead of pasting file contents",
                acpc_protocol::orchestration::DELEGATION_TASK_LIMIT_BYTES,
                task.len()
            ));
        }
        prepared.push((item.label, task));
    }
    let launch = crate::orchestration::assignment::resolve_downstream_assignment(&active).await;
    let specs = {
        let mut state = shared.state.lock().await;
        if state.active.as_ref().is_none_or(|current| {
            current.generation != active.generation || current.scope != active.scope
        }) {
            return Err("subagent delegation is not active for the current turn".to_owned());
        }
        if state.shutting_down {
            return Err("subagent control is shutting down".to_owned());
        }
        let live = state
            .assignments
            .values()
            .filter(|entry| {
                entry.parent_scope == active.scope
                    && entry.generation == active.generation
                    && entry.live()
            })
            .count();
        if live + prepared.len() > MAX_CHILDREN {
            return Err(format!(
                "active child limit reached ({live}/{MAX_CHILDREN}); wait for running children to finish or cancel an unneeded child before delegating more"
            ));
        }
        let unconsumed = state
            .assignments
            .values()
            .filter(|entry| {
                entry.parent_scope == active.scope
                    && entry.generation == active.generation
                    && entry.outcome.is_some()
                    && !entry.outcome_consumed
            })
            .count();
        if unconsumed >= MAX_MAILBOX_RESULTS {
            return Err(
                "subagent result mailbox is full; wait for completed assignments to be delivered"
                    .to_owned(),
            );
        }
        let mut specs = Vec::with_capacity(prepared.len());
        for (requested_label, task) in prepared {
            state.next_spawn_seq += 1;
            let spawn_seq = state.next_spawn_seq;
            let worker = requested_label
                .as_deref()
                .filter(|value| !value.trim().is_empty())
                .map(normalize_worker)
                .unwrap_or_else(|| format!("worker-{spawn_seq}"));
            let handle = uuid::Uuid::new_v4().to_string();
            let cancellation = active.sender.cancellation.child_token();
            state.assignments.insert(
                handle.clone(),
                AssignmentEntry {
                    handle: handle.clone(),
                    worker: worker.clone(),
                    parent_scope: active.scope.clone(),
                    generation: active.generation,
                    state: AssignmentLifecycle::Starting,
                    cancellation: cancellation.clone(),
                    outcome: None,
                    outcome_consumed: false,
                    reviews: Default::default(),
                },
            );
            specs.push((handle, worker, spawn_seq, task, cancellation));
        }
        specs
    };
    let mut delegated = Vec::with_capacity(specs.len());
    for (handle, worker, spawn_seq, task, cancellation) in specs {
        delegated.push(acpc_protocol::orchestration::SubagentDescriptor {
            handle: handle.clone(),
            label: worker.clone(),
            state: AssignmentLifecycle::Starting,
        });
        spawn_assignment_task(
            Arc::clone(&shared),
            active.clone(),
            worker,
            spawn_seq,
            handle,
            task,
            launch.clone(),
            cancellation,
        );
    }
    shared.notify_changed();
    output(DelegateOutput { delegated })
}

#[allow(clippy::too_many_arguments)]
fn spawn_assignment_task(
    shared: Arc<ControlShared>,
    active: ActiveContext,
    worker: String,
    spawn_seq: u64,
    handle: String,
    task: String,
    launch: crate::orchestration::control::AssignmentLaunch,
    cancellation: tokio_util::sync::CancellationToken,
) {
    tokio::spawn(async move {
        let started = std::time::Instant::now();
        let opening = crate::orchestration::assignment::open_assignment(
            Arc::clone(&shared),
            active.clone(),
            worker.clone(),
            spawn_seq,
            handle.clone(),
            &task,
            &launch,
            cancellation.clone(),
        );
        let (opened, startup_timed_out) =
            match tokio::time::timeout(std::time::Duration::from_secs(60), opening).await {
                Ok(opened) => (opened, false),
                Err(_) => (
                    Err(crate::orchestration::assignment::StartupFailure {
                        error: anyhow::anyhow!("worker startup timed out after 60 seconds"),
                        cancelled: cancellation.is_cancelled(),
                    }),
                    true,
                ),
            };
        match opened {
            Err(failure) => {
                let elapsed_ms = started.elapsed().as_millis().min(u128::from(u64::MAX)) as u64;
                let cancelled = failure.cancelled
                    || cancellation.is_cancelled()
                    || active.sender.cancellation.is_cancelled();
                let detail = if cancelled {
                    format!("worker '{worker}' cancelled")
                } else if startup_timed_out {
                    format!(
                        "child '{worker}' failed to start within 60s: {:#}",
                        failure.error
                    )
                } else {
                    format!("child '{worker}' failed to start: {:#}", failure.error)
                };
                let status = if cancelled {
                    acpc_protocol::orchestration::AssignmentOutcomeStatus::Cancelled
                } else {
                    acpc_protocol::orchestration::AssignmentOutcomeStatus::Failed
                };
                crate::orchestration::assignment::finalize_assignment(
                    &shared,
                    &active,
                    &worker,
                    spawn_seq,
                    &handle,
                    &launch,
                    launch.model_id.as_deref(),
                    launch.effort.as_deref(),
                    elapsed_ms,
                    status,
                    crate::orchestration::messages::bounded_report(&detail),
                )
                .await;
            }
            Ok(opened) => {
                crate::orchestration::assignment::run_assignment(
                    shared,
                    active,
                    worker,
                    spawn_seq,
                    handle,
                    task,
                    cancellation,
                    launch,
                    opened,
                    started,
                )
                .await;
            }
        };
    });
}

pub(super) async fn cancel_subagent(
    shared: Arc<ControlShared>,
    active: ActiveContext,
    handle: String,
) -> Result<String, String> {
    let (label, already_finished, terminal_state) = {
        let mut state = shared.state.lock().await;
        let Some(entry) = state.assignments.get_mut(&handle).filter(|entry| {
            entry.parent_scope == active.scope && entry.generation == active.generation
        }) else {
            return Err(format!("unknown child handle '{handle}'"));
        };
        let label = entry.worker.clone();
        if entry.live() {
            entry.cancellation.cancel();
            (label, false, None)
        } else {
            (label, true, Some(entry.state))
        }
    };
    shared.notify_changed();
    if already_finished {
        return output(CancelSubagentOutput {
            handle,
            label,
            status: CancelSubagentStatus::AlreadyFinished,
            already_finished: true,
            terminal_state,
        });
    }
    loop {
        let notified = shared.state_changed.notified();
        tokio::pin!(notified);
        notified.as_mut().enable();
        let done = {
            let state = shared.state.lock().await;
            state
                .assignments
                .get(&handle)
                .is_none_or(|entry| !entry.live())
        };
        if done {
            return output(CancelSubagentOutput {
                handle,
                label,
                status: CancelSubagentStatus::Cancelled,
                already_finished: false,
                terminal_state: None,
            });
        }
        tokio::select! {
            _ = active.sender.cancellation.cancelled() => {
                return Err("orchestration turn cancelled".to_owned());
            }
            _ = notified.as_mut() => {}
        }
    }
}

pub(super) async fn resolve_subagent_review(
    shared: Arc<ControlShared>,
    active: ActiveContext,
    ticket: String,
    response: ReviewResponse,
) -> Result<String, String> {
    let located = {
        let mut state = shared.state.lock().await;
        let mut located = None;
        for (handle, entry) in state.assignments.iter_mut() {
            if entry.parent_scope != active.scope || entry.generation != active.generation {
                continue;
            }
            if entry.reviews.contains_key(&ticket) {
                located = Some((handle.clone(), entry.reviews.remove(&ticket)));
                break;
            }
        }
        located.and_then(|(handle, review)| review.map(|review| (handle, review)))
    };
    let Some((handle, review)) = located else {
        return Err(format!(
            "review ticket '{ticket}' is not pending (already resolved or invalid)"
        ));
    };
    let decision = match &response {
        ReviewResponse::AllowOnce => "allow_once",
        ReviewResponse::Deny => "deny",
        ReviewResponse::Escalate => "escalate",
        ReviewResponse::Answer { .. } => "answer",
        ReviewResponse::Cancel => "cancel",
    };
    let allowed = review.expectation.allowed_decisions();
    if !allowed.contains(&decision) {
        let message = format!(
            "decision '{decision}' is not allowed for ticket '{ticket}'; allowed decisions: {}",
            allowed.join(", ")
        );
        restore_review(&shared, &active, handle, review).await;
        return Err(message);
    }
    if matches!(response, ReviewResponse::Escalate) {
        match escalate_review(&shared, &handle, review, &active).await {
            Ok(()) => {
                shared.notify_changed();
                return output(ReviewResolutionOutput {
                    ticket,
                    status: ReviewResolutionStatus::Resolved,
                });
            }
            Err(failure) => {
                if let Some(review) = failure.review {
                    restore_review(&shared, &active, handle, *review).await;
                }
                shared.notify_changed();
                return Err(failure.message);
            }
        }
    }
    let reply = match (&review.expectation, response) {
        (
            ReviewExpectation::Permission {
                allow_once,
                reject_once: _,
            },
            ReviewResponse::AllowOnce,
        ) => {
            let Some(option) = allow_once.as_deref() else {
                restore_review(&shared, &active, handle, review).await;
                return Err("review does not offer an allow-once response".to_owned());
            };
            permission_reply(review.rpc_id.clone(), Some(option))
        }
        (ReviewExpectation::Permission { reject_once, .. }, ReviewResponse::Deny) => {
            permission_reply(review.rpc_id.clone(), reject_once.as_deref())
        }
        (ReviewExpectation::Permission { .. }, ReviewResponse::Cancel) => {
            permission_reply(review.rpc_id.clone(), None)
        }
        (ReviewExpectation::Form { schema }, ReviewResponse::Answer { content }) => {
            let Some(content) = content.as_object().cloned() else {
                restore_review(&shared, &active, handle, review).await;
                return Err("question answer must be a JSON object".to_owned());
            };
            if let Some((field, error)) = schema.content_error(&content) {
                restore_review(&shared, &active, handle, review).await;
                return Err(format!(
                    "invalid answer for ticket '{ticket}' at field '{field}': {error}"
                ));
            }
            decision_reply(review.rpc_id.clone(), "accept", Some(content))
        }
        (ReviewExpectation::Form { .. }, ReviewResponse::Deny) => {
            decision_reply(review.rpc_id.clone(), "decline", None)
        }
        (ReviewExpectation::Form { .. }, ReviewResponse::Cancel) => {
            decision_reply(review.rpc_id.clone(), "cancel", None)
        }
        (_, _) => {
            restore_review(&shared, &active, handle, review).await;
            return Err("review response does not match the request kind".to_owned());
        }
    };
    if review.response.send(reply).is_err() {
        return Err("subagent review waiter is no longer active".to_owned());
    }
    let more_reviews = {
        let state = shared.state.lock().await;
        state
            .assignments
            .get(&handle)
            .is_some_and(|entry| !entry.reviews.is_empty())
    };
    if !more_reviews {
        shared
            .set_assignment_state(&handle, AssignmentLifecycle::Running)
            .await;
    }
    shared.notify_changed();
    output(ReviewResolutionOutput {
        ticket,
        status: ReviewResolutionStatus::Resolved,
    })
}

pub(crate) async fn invoke_batch(
    shared: Arc<ControlShared>,
    actions: Vec<WorkerInvocation>,
) -> Vec<(String, String, bool)> {
    let mut outcomes = Vec::new();
    for action in actions {
        let label = match &action {
            WorkerInvocation::Delegate { tasks } => format!("delegate:{}", tasks.len()),
            WorkerInvocation::Cancel { handle } => format!("cancel:{handle}"),
            WorkerInvocation::ResolveReview { ticket, .. } => format!("resolve_review:{ticket}"),
        };
        match shared.invoke(action).await {
            Ok(text) => outcomes.push((label, text, true)),
            Err(text) => outcomes.push((label, text, false)),
        }
    }
    outcomes
}
