use std::sync::Arc;

use acpc_protocol::orchestration::{
    AssignmentLifecycle, ReviewResponse, SubagentOperationOutput,
};
use uuid::Uuid;

use crate::approvals::broker::ApprovalOpening;
use crate::approvals::elicitation_request::decision_reply;
use crate::approvals::permission_request::reply as permission_reply;
use crate::orchestration::answer::redact_text;
use crate::orchestration::control::{
    ActiveContext, AssignmentEntry, AssignmentReview, ControlShared, MAX_CHILDREN,
    MAX_MAILBOX_RESULTS, ReviewExpectation, ReviewReopen, WorkerInvocation,
};
use crate::orchestration::worker_names::normalize_worker;

fn sanitize_task(shared: &ControlShared, task: String) -> String {
    redact_text(
        &task,
        &[shared.token.clone(), shared.endpoint().location.clone()],
    )
}

fn output(value: SubagentOperationOutput) -> Result<String, String> {
    serde_json::to_string(&value).map_err(|_| "failed to encode subagent result".to_owned())
}

fn owned_entry<'a>(
    state: &'a crate::orchestration::control::ControlState,
    active: &ActiveContext,
    handle: &str,
) -> Option<&'a AssignmentEntry> {
    state
        .assignments
        .get(handle)
        .filter(|entry| entry.parent_scope == active.scope && entry.generation == active.generation)
}

pub(super) async fn spawn_subagent(
    shared: Arc<ControlShared>,
    active: ActiveContext,
    requested_label: Option<String>,
    task: String,
) -> Result<String, String> {
    if active.sender.cancellation.is_cancelled() {
        return Err("orchestration turn cancelled".to_owned());
    }
    let task = sanitize_task(&shared, task);
    if task.trim().is_empty() {
        return Err("spawn_subagent requires a nonempty task".to_owned());
    }
    if task.len() > 16384 {
        return Err("spawn_subagent task exceeds the 16384 byte limit".to_owned());
    }
    let projection_id = Uuid::new_v4().to_string();
    let assignment_token = active.sender.cancellation.child_token();
    let launch = crate::orchestration::assignment::resolve_downstream_assignment(&active).await;
    let spawn_allocation = {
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
        if live >= MAX_CHILDREN {
            return Err(format!(
                "subagent live limit reached ({MAX_CHILDREN}); await or cancel active assignments"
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
            return Err("subagent result mailbox is full; await completed assignments".to_owned());
        }
        state.next_spawn_seq += 1;
        let spawn_seq = state.next_spawn_seq;
        let worker = requested_label
            .as_deref()
            .filter(|value| !value.trim().is_empty())
            .map(normalize_worker)
            .unwrap_or_else(|| format!("worker-{spawn_seq}"));
        state.assignments.insert(
            projection_id.clone(),
            AssignmentEntry {
                handle: projection_id.clone(),
                worker: worker.clone(),
                parent_scope: active.scope.clone(),
                generation: active.generation,
                state: AssignmentLifecycle::Starting,
                cancellation: assignment_token.clone(),
                cancel_requested: false,
                outcome: None,
                outcome_consumed: false,
                outcome_joined: false,
                reviews: Default::default(),
            },
        );
        (spawn_seq, worker)
    };
    let (spawn_seq, worker) = spawn_allocation;
    let started = std::time::Instant::now();
    let opening = crate::orchestration::assignment::open_assignment(
        Arc::clone(&shared),
        active.clone(),
        worker.clone(),
        spawn_seq,
        projection_id.clone(),
        &task,
        &launch,
        assignment_token.clone(),
    );
    let opened = match tokio::time::timeout(std::time::Duration::from_secs(60), opening).await {
        Ok(opened) => opened,
        Err(_) => Err(crate::orchestration::assignment::StartupFailure {
            error: anyhow::anyhow!("worker startup timed out after 60 seconds"),
            cancelled: assignment_token.is_cancelled(),
        }),
    };
    let opened = match opened {
        Ok(opened) => opened,
        Err(failure) => {
            let elapsed_ms = started.elapsed().as_millis().min(u128::from(u64::MAX)) as u64;
            let cancelled = failure.cancelled
                || assignment_token.is_cancelled()
                || active.sender.cancellation.is_cancelled();
            let detail = if cancelled {
                format!("worker '{worker}' cancelled")
            } else {
                format!("worker '{worker}' failed to start: {:#}", failure.error)
            };
            let (status, report) = if cancelled {
                (
                    acpc_protocol::orchestration::AssignmentOutcomeStatus::Cancelled,
                    crate::orchestration::messages::bounded_report(&detail),
                )
            } else {
                (
                    acpc_protocol::orchestration::AssignmentOutcomeStatus::Failed,
                    crate::orchestration::messages::bounded_report(&detail),
                )
            };
            crate::orchestration::assignment::finalize_assignment(
                &shared,
                &active,
                &worker,
                spawn_seq,
                &projection_id,
                &launch,
                launch.model_id.as_deref(),
                launch.effort.as_deref(),
                elapsed_ms,
                status,
                report,
                true,
            )
            .await;
            shared.notify_changed();
            return Err(detail);
        }
    };
    let task_shared = Arc::clone(&shared);
    let task_active = active.clone();
    let task_worker = worker.clone();
    let task_handle = projection_id.clone();
    let task_launch = launch.clone();
    tokio::spawn(async move {
        crate::orchestration::assignment::run_assignment(
            task_shared,
            task_active,
            task_worker,
            spawn_seq,
            task_handle,
            task,
            assignment_token,
            task_launch,
            opened,
            started,
        )
        .await;
    });
    shared.notify_changed();
    output(SubagentOperationOutput::Spawned {
        handle: projection_id,
        label: worker,
        state: AssignmentLifecycle::Running,
    })
}

pub(super) async fn await_subagent(
    shared: Arc<ControlShared>,
    active: ActiveContext,
    handles: Vec<String>,
    timeout_seconds: Option<u64>,
) -> Result<String, String> {
    let wait = timeout_seconds.unwrap_or(120);
    let started = std::time::Instant::now();
    let deadline = started + std::time::Duration::from_secs(wait);
    let mut unique = Vec::new();
    for handle in handles {
        if !unique.contains(&handle) {
            unique.push(handle);
        }
    }
    let handles = unique;
    let mut errors = Vec::new();
    let mut valid = Vec::new();
    {
        let state = shared.state.lock().await;
        for handle in &handles {
            match owned_entry(&state, &active, handle) {
                None => errors.push(acpc_protocol::orchestration::AwaitHandleError {
                    handle: handle.clone(),
                    message: "unknown or inaccessible subagent handle".to_owned(),
                }),
                Some(entry) if entry.outcome.is_some() && entry.outcome_consumed => {
                    let message = if entry.outcome_joined {
                        "subagent result was already delivered in the join summary; use that outcome directly"
                    } else {
                        "subagent result was already consumed"
                    };
                    errors.push(acpc_protocol::orchestration::AwaitHandleError {
                        handle: handle.clone(),
                        message: message.to_owned(),
                    });
                }
                Some(_) => valid.push(handle.clone()),
            }
        }
    }
    if valid.is_empty() {
        let detail = errors
            .iter()
            .map(|error| format!("{}: {}", error.handle, error.message))
            .collect::<Vec<_>>()
            .join("; ");
        return Err(format!(
            "await_subagent cannot wait on any supplied handle: {detail}"
        ));
    }
    loop {
        let notified = shared.state_changed.notified();
        tokio::pin!(notified);
        notified.as_mut().enable();
        let ready = {
            let mut state = shared.state.lock().await;
            let mut outcomes = Vec::new();
            let mut reviews = Vec::new();
            let mut pending = Vec::new();
            let elapsed_ms = started.elapsed().as_millis().min(u128::from(u64::MAX)) as u64;
            for handle in &valid {
                let Some(entry) = state.assignments.get(handle) else {
                    continue;
                };
                let mut handle_ready = false;
                for review in entry.reviews.values() {
                    handle_ready = true;
                    reviews.push(review.view());
                }
                if let Some(outcome) = entry.outcome.clone()
                    && !entry.outcome_consumed
                {
                    handle_ready = true;
                    outcomes.push(outcome);
                }
                if !handle_ready {
                    pending.push(acpc_protocol::orchestration::PendingHandle {
                        handle: handle.clone(),
                        label: entry.worker.clone(),
                        state: entry.state,
                        elapsed_ms,
                    });
                }
            }
            if !outcomes.is_empty() || !reviews.is_empty() {
                for outcome in &outcomes {
                    if let Some(entry) = state.assignments.get_mut(&outcome.handle) {
                        entry.outcome_consumed = true;
                    }
                }
                let result = acpc_protocol::orchestration::AwaitResult {
                    outcomes,
                    reviews,
                    pending,
                    errors: errors.clone(),
                };
                Some(
                    serde_json::to_string(&result)
                        .map_err(|_| "failed to encode subagent result".to_owned()),
                )
            } else {
                None
            }
        };
        if let Some(result) = ready {
            return result;
        }
        let now = std::time::Instant::now();
        if now >= deadline {
            let state = shared.state.lock().await;
            let elapsed_ms = started.elapsed().as_millis().min(u128::from(u64::MAX)) as u64;
            let pending = valid
                .iter()
                .map(|handle| {
                    let (label, lifecycle) = state
                        .assignments
                        .get(handle)
                        .map(|entry| (entry.worker.clone(), entry.state))
                        .unwrap_or_else(|| ("unknown".to_owned(), AssignmentLifecycle::Running));
                    acpc_protocol::orchestration::PendingHandle {
                        handle: handle.clone(),
                        label,
                        state: lifecycle,
                        elapsed_ms,
                    }
                })
                .collect();
            let result = acpc_protocol::orchestration::AwaitResult {
                outcomes: Vec::new(),
                reviews: Vec::new(),
                pending,
                errors: errors.clone(),
            };
            return serde_json::to_string(&result)
                .map_err(|_| "failed to encode subagent result".to_owned());
        }
        tokio::select! {
            _ = active.sender.cancellation.cancelled() => {
                return Err("orchestration turn cancelled".to_owned());
            }
            _ = tokio::time::sleep_until(tokio::time::Instant::from_std(deadline)) => {}
            _ = notified.as_mut() => {}
        }
    }
}

pub(super) async fn cancel_subagent(
    shared: Arc<ControlShared>,
    active: ActiveContext,
    handle: String,
) -> Result<String, String> {
    let (already_requested, worker) = {
        let mut state = shared.state.lock().await;
        let Some(entry) = owned_entry(&state, &active, &handle) else {
            return Err("unknown or inaccessible subagent handle".to_owned());
        };
        let already_requested = entry.cancel_requested || entry.outcome.is_some();
        let worker = entry.worker.clone();
        if entry.live() {
            let entry = state
                .assignments
                .get_mut(&handle)
                .unwrap_or_else(|| unreachable!("assignment key reloaded"));
            entry.cancel_requested = true;
            entry.cancellation.cancel();
        }
        (already_requested, worker)
    };
    shared.notify_changed();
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
            return output(SubagentOperationOutput::Cancelled {
                handle,
                label: worker,
                already_requested,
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
        return Err("unknown, stale or inaccessible subagent review ticket".to_owned());
    };
    if matches!(response, ReviewResponse::Escalate) {
        match escalate_review(&shared, &handle, review, &active).await {
            Ok(()) => {
                shared.notify_changed();
                return output(SubagentOperationOutput::ReviewResolved { ticket });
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
            if let Some(error) = schema.content_error(&content) {
                restore_review(&shared, &active, handle, review).await;
                return Err(format!(
                    "question answer does not satisfy the requested form: {error}"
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
    output(SubagentOperationOutput::ReviewResolved { ticket })
}

async fn restore_review(
    shared: &ControlShared,
    active: &ActiveContext,
    handle: String,
    review: crate::orchestration::control::AssignmentReview,
) {
    let mut state = shared.state.lock().await;
    if let Some(entry) = state.assignments.get_mut(&handle)
        && entry.parent_scope == active.scope
        && entry.generation == active.generation
    {
        entry.reviews.insert(review.ticket.clone(), review);
    }
}

pub(crate) struct ReviewEscalationFailure {
    pub(crate) message: String,
    pub(crate) review: Option<Box<AssignmentReview>>,
}

async fn escalate_review(
    shared: &Arc<ControlShared>,
    source_handle: &str,
    mut review: AssignmentReview,
    active: &ActiveContext,
) -> Result<(), ReviewEscalationFailure> {
    let Some(parent) = shared.parent() else {
        return escalate_to_user(active, review).await;
    };
    review.revision = review.revision.saturating_add(1);
    let mut review_slot = Some(review);
    let mut inserted = false;
    {
        let mut state = parent.control.state.lock().await;
        if let Some(review) = review_slot.take() {
            if let Some(entry) = state
                .assignments
                .get_mut(&parent.assignment_handle)
                .filter(|entry| entry.live())
            {
                entry.state = AssignmentLifecycle::WaitingForReview;
                entry.reviews.insert(review.ticket.clone(), review);
                inserted = true;
            } else {
                review_slot = Some(review);
            }
        }
    }
    if !inserted {
        return Err(ReviewEscalationFailure {
            message: "parent assignment is no longer available for escalation".to_owned(),
            review: review_slot.map(Box::new),
        });
    }
    parent.control.notify_changed();
    let _ = source_handle;
    Ok(())
}

async fn escalate_to_user(
    active: &ActiveContext,
    review: AssignmentReview,
) -> Result<(), ReviewEscalationFailure> {
    let Some(broker) = active.sender.broker.as_ref() else {
        return Err(ReviewEscalationFailure {
            message: "no user decision channel is available for escalation".to_owned(),
            review: Some(Box::new(review)),
        });
    };
    escalate_review_to_user(broker, review).await
}

pub(crate) async fn escalate_review_to_user(
    broker: &crate::approvals::DecisionBroker,
    review: AssignmentReview,
) -> Result<(), ReviewEscalationFailure> {
    let scoped = broker.scoped_with_origin(review.scope, review.actor.clone());
    let opening = match &review.reopen {
        ReviewReopen::Permission { params, version } => scoped
            .open_request(review.rpc_id.clone(), params, *version)
            .await
            .map_err(|error| error.to_string()),
        ReviewReopen::Form { params, native_id } => scoped
            .open_form(review.rpc_id.clone(), params, native_id)
            .await
            .map_err(|error| error.to_string()),
    };
    let opening = match opening {
        Ok(opening) => opening,
        Err(error) => {
            return Err(ReviewEscalationFailure {
                message: error,
                review: Some(Box::new(review)),
            });
        }
    };
    let AssignmentReview {
        rpc_id,
        expectation,
        response,
        ..
    } = review;
    let cancelled = match expectation {
        ReviewExpectation::Permission { .. } => permission_reply(rpc_id.clone(), None),
        ReviewExpectation::Form { .. } => decision_reply(rpc_id.clone(), "cancel", None),
    };
    match opening {
        ApprovalOpening::Reply(reply) => {
            let _ = response.send(reply);
        }
        ApprovalOpening::Pending { response: reopened } => {
            tokio::spawn(async move {
                let reply = reopened.await.unwrap_or(cancelled);
                let _ = response.send(reply);
            });
        }
        ApprovalOpening::Ignored => {
            let _ = response.send(cancelled);
        }
    }
    Ok(())
}

pub(crate) fn timeout_only_results(
    all_awaits: bool,
    results: &[(String, String, bool)],
) -> bool {
    all_awaits
        && !results.is_empty()
        && results.iter().all(|(_, text, ok)| {
            if !ok {
                return false;
            }
            let Ok(parsed) = serde_json::from_str::<serde_json::Value>(text) else {
                return false;
            };
            let empty = |key: &str| {
                parsed
                    .get(key)
                    .and_then(serde_json::Value::as_array)
                    .is_none_or(|items| items.is_empty())
            };
            empty("outcomes") && empty("reviews") && empty("errors")
        })
}

pub(super) async fn invoke_batch(
    shared: Arc<ControlShared>,
    actions: Vec<WorkerInvocation>,
) -> Vec<(String, String, bool)> {
    let mut outcomes = Vec::new();
    for action in actions {
        let label = match &action {
            WorkerInvocation::Spawn { label, .. } => {
                format!("worker:{}", label.as_deref().unwrap_or("auto"))
            }
            WorkerInvocation::Await { handles, .. } => format!("handles:{}", handles.join(",")),
            WorkerInvocation::Cancel { handle } => format!("handle:{handle}"),
            WorkerInvocation::ResolveReview { ticket, .. } => format!("ticket:{ticket}"),
        };
        match shared.invoke(action).await {
            Ok(text) => outcomes.push((label, text, true)),
            Err(text) => outcomes.push((label, text, false)),
        }
    }
    outcomes
}
