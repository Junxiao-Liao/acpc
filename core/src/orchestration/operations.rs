use std::collections::HashSet;
use std::sync::Arc;

use acpc_protocol::orchestration::{
    AssignmentLifecycle, CancelSubagentOutput, CancelSubagentStatus, DelegateOutput, DelegatedTask,
    ReviewResolutionOutput, ReviewResolutionStatus, ReviewResponse,
};
use serde::Serialize;

use crate::approvals::elicitation_request::decision_reply;
use crate::approvals::permission_request::reply as permission_reply;
use crate::local_events::now_ms;
use crate::local_events::subagent_assignments::{
    STATUS_RUNNING, SubagentAssignmentRecord,
};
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
            "provide 'task' and/or 'resume_handle' for one assignment, or 'tasks' (non-empty array), without mixing single-assignment keys into a batch"
                .to_owned(),
        );
    }
    let launch = crate::orchestration::assignment::resolve_downstream_assignment(&active).await;
    let mut prepared = Vec::with_capacity(tasks.len());
    let mut resume_handles = HashSet::new();
    for item in tasks {
        let guidance = item
            .task
            .map(|task| sanitize_task(&shared, task))
            .filter(|task| !task.trim().is_empty());
        if let Some(task) = guidance.as_deref()
            && task.len() > acpc_protocol::orchestration::DELEGATION_TASK_LIMIT_BYTES
        {
            return Err(format!(
                "task exceeds {}-byte limit (got {} bytes); split into smaller assignments or pass file paths instead of pasting file contents",
                acpc_protocol::orchestration::DELEGATION_TASK_LIMIT_BYTES,
                task.len()
            ));
        }
        let timeout_secs = item
            .timeout_secs
            .unwrap_or(active.config.delegation_timeout_secs)
            .clamp(
                1,
                acpc_protocol::orchestration::DELEGATION_MAX_TIMEOUT_SECS,
            );
        let resume_record = match item.resume_handle.as_deref() {
            Some(handle) => {
                let record = active
                    .config
                    .store
                    .load_subagent_assignment(&active.config.logical_session_id, handle)
                    .await
                    .map_err(|_| "subagent assignment ledger unavailable".to_owned())?
                    .ok_or_else(|| format!("unknown resumable child handle '{handle}'"))?;
                if record.parent_scope != active.scope {
                    return Err(format!(
                        "child handle '{handle}' belongs to a different parent scope"
                    ));
                }
                if !record.resumable() {
                    return Err(format!(
                        "child handle '{handle}' is not a failed, cancelled, or orphaned assignment"
                    ));
                }
                if !resume_handles.insert(record.handle.clone()) {
                    return Err(format!(
                        "resume_handle '{}' is duplicated in the delegation batch",
                        record.handle
                    ));
                }
                Some(record)
            }
            None => None,
        };
        let (task, stored_task) = match (resume_record.as_ref(), guidance) {
            (Some(record), guidance) => {
                let task = match guidance {
                    Some(guidance) => guidance,
                    None => crate::orchestration::policy::resume_default_guidance()
                        .map_err(|_| "failed to render subagent resume guidance".to_owned())?,
                };
                (task, record.task_text.clone())
            }
            (None, Some(task)) => (task.clone(), task),
            (None, None) => return Err("task must be a non-empty string".to_owned()),
        };
        prepared.push(PreparedAssignment {
            requested_label: item.label,
            task,
            stored_task,
            resume_record,
            native_resume: item.native_resume,
            timeout_secs,
        });
    }
    let (specs, replaced_entries) = {
        let mut state = shared.state.lock().await;
        if state.active.as_ref().is_none_or(|current| {
            current.generation != active.generation || current.scope != active.scope
        }) {
            return Err("subagent delegation is not active for the current turn".to_owned());
        }
        if state.shutting_down {
            return Err("subagent control is shutting down".to_owned());
        }
        for item in &prepared {
            if let Some(record) = item.resume_record.as_ref()
                && state
                    .assignments
                    .get(&record.handle)
                    .is_some_and(AssignmentEntry::live)
            {
                return Err(format!(
                    "child handle '{}' is still running and cannot be resumed",
                    record.handle
                ));
            }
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
        let timestamp = now_ms().map_err(|_| "system clock unavailable".to_owned())?;
        let mut specs = Vec::with_capacity(prepared.len());
        let mut replaced_entries = Vec::new();
        for item in prepared {
            state.next_spawn_seq += 1;
            let spawn_seq = state.next_spawn_seq;
            let mut resume_record = item.resume_record;
            let handle = resume_record
                .as_ref()
                .map(|record| record.handle.clone())
                .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
            let attempt = resume_record
                .as_ref()
                .map(|record| record.attempt.saturating_add(1).max(1))
                .unwrap_or(1);
            if let Some(record) = resume_record.as_mut() {
                record.attempt = attempt;
            }
            let worker = item
                .requested_label
                .as_deref()
                .filter(|value| !value.trim().is_empty())
                .map(normalize_worker)
                .or_else(|| {
                    resume_record
                        .as_ref()
                        .map(|record| record.worker_name.clone())
                })
                .unwrap_or_else(|| format!("worker-{spawn_seq}"));
            let cancellation = active.sender.cancellation.child_token();
            let previous = state.assignments.insert(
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
            if let Some(previous) = previous {
                replaced_entries.push((handle.clone(), previous));
            }
            let record = SubagentAssignmentRecord {
                handle: handle.clone(),
                session_id: active.config.logical_session_id.clone(),
                parent_scope: active.scope.clone(),
                tier: launch.tier.as_str().to_owned(),
                worker_name: worker.clone(),
                spawn_seq,
                harness_id: launch.harness_id.clone(),
                native_session_id: resume_record
                    .as_ref()
                    .filter(|record| record.harness_id == launch.harness_id)
                    .and_then(|record| record.native_session_id.clone()),
                task_text: item.stored_task.clone(),
                attempt,
                status: STATUS_RUNNING.to_owned(),
                failure_class: None,
                last_summary: None,
                outcome_consumed: false,
                created_at_ms: timestamp,
                updated_at_ms: timestamp,
                ended_at_ms: None,
            };
            specs.push((
                crate::orchestration::assignment::AssignmentSpec {
                    handle,
                    worker,
                    spawn_seq,
                    task: item.task,
                    resume_record,
                    native_resume: item.native_resume,
                    timeout_secs: item.timeout_secs,
                },
                record,
                cancellation,
            ));
        }
        (specs, replaced_entries)
    };
    let records = specs
        .iter()
        .map(|(_, record, _)| record.clone())
        .collect::<Vec<_>>();
    if let Err(error) = active
        .config
        .store
        .upsert_subagent_assignments(records)
        .await
    {
        {
            let mut state = shared.state.lock().await;
            for (spec, _, _) in &specs {
                state.assignments.remove(&spec.handle);
            }
            for (handle, entry) in replaced_entries {
                state.assignments.insert(handle, entry);
            }
        }
        shared.notify_changed();
        return Err(format!(
            "subagent assignment ledger unavailable; delegation was not started: {error:#}"
        ));
    }
    let mut delegated = Vec::with_capacity(specs.len());
    for (spec, _, cancellation) in specs {
        delegated.push(acpc_protocol::orchestration::SubagentDescriptor {
            handle: spec.handle.clone(),
            label: spec.worker.clone(),
            state: AssignmentLifecycle::Starting,
        });
        spawn_assignment_task(
            Arc::clone(&shared),
            active.clone(),
            spec,
            launch.clone(),
            cancellation,
        );
    }
    shared.notify_changed();
    output(DelegateOutput { delegated })
}

struct PreparedAssignment {
    requested_label: Option<String>,
    task: String,
    stored_task: String,
    resume_record: Option<SubagentAssignmentRecord>,
    native_resume: bool,
    timeout_secs: u64,
}

fn spawn_assignment_task(
    shared: Arc<ControlShared>,
    active: ActiveContext,
    spec: crate::orchestration::assignment::AssignmentSpec,
    launch: crate::orchestration::control::AssignmentLaunch,
    cancellation: tokio_util::sync::CancellationToken,
) {
    tokio::spawn(async move {
        let started = std::time::Instant::now();
        let (timeout_hit, timeout_task) = crate::orchestration::assignment::start_timeout_watch(
            spec.timeout_secs,
            cancellation.clone(),
            active.sender.cancellation.clone(),
        );
        let opening = crate::orchestration::assignment::open_assignment(
            Arc::clone(&shared),
            active.clone(),
            &spec,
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
                timeout_task.abort();
                let worker = spec.worker.clone();
                let spawn_seq = spec.spawn_seq;
                let handle = spec.handle.clone();
                let elapsed_ms = started.elapsed().as_millis().min(u128::from(u64::MAX)) as u64;
                let runtime_timed_out = timeout_hit.load(std::sync::atomic::Ordering::SeqCst);
                let cancelled = !runtime_timed_out
                    && (failure.cancelled
                        || cancellation.is_cancelled()
                        || active.sender.cancellation.is_cancelled());
                let detail = if runtime_timed_out {
                    format!(
                        "worker '{worker}' timed out after {} seconds",
                        spec.timeout_secs
                    )
                } else if cancelled {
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
                let failure_class = if runtime_timed_out {
                    Some(acpc_protocol::orchestration::SubagentFailureClass::Timeout)
                } else if cancelled {
                    Some(acpc_protocol::orchestration::SubagentFailureClass::Cancelled)
                } else if startup_timed_out {
                    Some(acpc_protocol::orchestration::SubagentFailureClass::Timeout)
                } else {
                    Some(crate::orchestration::assignment::classify_subagent_error(
                        &failure.error,
                    ))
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
                    None,
                    elapsed_ms,
                    status,
                    failure_class,
                    crate::orchestration::messages::bounded_report(&detail),
                )
                .await;
            }
            Ok(opened) => {
                crate::orchestration::assignment::run_assignment(
                    shared,
                    active,
                    spec,
                    cancellation,
                    launch,
                    opened,
                    started,
                    timeout_hit,
                )
                .await;
                timeout_task.abort();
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
