use super::{
    ActiveContext, Arc, AssignmentEntry, AssignmentLaunch, AssignmentLifecycle, AssignmentSpec,
    ControlShared, ControlState, DelegateOutput, DelegatedTask, HashSet, MAX_CHILDREN,
    MAX_MAILBOX_RESULTS, STATUS_RUNNING, SubagentAssignmentRecord, normalize_worker, now_ms,
    output, sanitize_task,
};

struct PreparedAssignment {
    requested_label: Option<String>,
    task: String,
    stored_task: String,
    resume_record: Option<SubagentAssignmentRecord>,
    native_resume: bool,
    timeout_secs: u64,
    launch: AssignmentLaunch,
}

struct PlannedAssignment {
    spec: AssignmentSpec,
    record: SubagentAssignmentRecord,
    launch: AssignmentLaunch,
    cancellation: tokio_util::sync::CancellationToken,
}

struct ClaimedAssignments {
    planned: Vec<PlannedAssignment>,
    replaced_entries: Vec<(String, AssignmentEntry)>,
}

pub(crate) async fn delegate_subagents(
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
    let mut prepared = Vec::with_capacity(tasks.len());
    let mut resume_handles = HashSet::new();
    for item in tasks {
        prepared.push(prepare_assignment(&shared, &active, item, &mut resume_handles).await?);
    }
    let claimed = claim_assignments(&shared, &active, prepared).await?;
    let records = claimed
        .planned
        .iter()
        .map(|planned| planned.record.clone())
        .collect::<Vec<_>>();
    if let Err(error) = active
        .config
        .store
        .upsert_subagent_assignments(records)
        .await
    {
        rollback_claimed(&shared, claimed).await;
        return Err(format!(
            "subagent assignment ledger unavailable; delegation was not started: {error:#}"
        ));
    }
    let mut delegated = Vec::with_capacity(claimed.planned.len());
    for planned in claimed.planned {
        delegated.push(acpc_protocol::orchestration::SubagentDescriptor {
            handle: planned.spec.handle.clone(),
            label: planned.spec.worker.clone(),
            candidate: planned.launch.candidate.clone(),
            state: AssignmentLifecycle::Starting,
        });
        spawn_assignment_task(
            Arc::clone(&shared),
            active.clone(),
            planned.spec,
            planned.launch,
            planned.cancellation,
        );
    }
    shared.notify_changed();
    output(DelegateOutput { delegated })
}

async fn prepare_assignment(
    shared: &ControlShared,
    active: &ActiveContext,
    item: DelegatedTask,
    resume_handles: &mut HashSet<String>,
) -> Result<PreparedAssignment, String> {
    let guidance = item
        .task
        .map(|task| sanitize_task(shared, &task))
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
        .clamp(1, acpc_protocol::orchestration::DELEGATION_MAX_TIMEOUT_SECS);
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
    let launch = crate::orchestration::assignment::resolve_downstream_assignment(
        active,
        item.candidate.as_deref(),
        resume_record.as_ref(),
    )
    .await?;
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
    Ok(PreparedAssignment {
        requested_label: item.label,
        task,
        stored_task,
        resume_record,
        native_resume: item.native_resume,
        timeout_secs,
        launch,
    })
}

async fn claim_assignments(
    shared: &ControlShared,
    active: &ActiveContext,
    prepared: Vec<PreparedAssignment>,
) -> Result<ClaimedAssignments, String> {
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
    let mut planned = Vec::with_capacity(prepared.len());
    let mut replaced_entries = Vec::new();
    for item in prepared {
        let (assignment, replaced) = plan_assignment(&mut state, active, item, timestamp);
        planned.push(assignment);
        if let Some(replaced) = replaced {
            replaced_entries.push(replaced);
        }
    }
    Ok(ClaimedAssignments {
        planned,
        replaced_entries,
    })
}

fn plan_assignment(
    state: &mut ControlState,
    active: &ActiveContext,
    item: PreparedAssignment,
    timestamp: i64,
) -> (PlannedAssignment, Option<(String, AssignmentEntry)>) {
    let launch = item.launch;
    state.next_spawn_seq += 1;
    let spawn_seq = state.next_spawn_seq;
    let mut resume_record = item.resume_record;
    let handle = resume_record.as_ref().map_or_else(
        || uuid::Uuid::new_v4().to_string(),
        |record| record.handle.clone(),
    );
    let attempt = resume_record
        .as_ref()
        .map_or(1, |record| record.attempt.saturating_add(1).max(1));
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
            candidate: launch.candidate.clone(),
            parent_scope: active.scope.clone(),
            generation: active.generation,
            state: AssignmentLifecycle::Starting,
            cancellation: cancellation.clone(),
            outcome: None,
            outcome_consumed: false,
            reviews: Default::default(),
        },
    );
    let record = SubagentAssignmentRecord {
        handle: handle.clone(),
        session_id: active.config.logical_session_id.clone(),
        parent_scope: active.scope.clone(),
        tier: launch.tier.as_str().to_owned(),
        worker_name: worker.clone(),
        spawn_seq,
        harness_id: launch.harness_id.clone(),
        model_id: launch.model_id.clone(),
        effort: launch.effort.clone(),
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
    let planned = PlannedAssignment {
        spec: AssignmentSpec {
            handle: handle.clone(),
            worker,
            spawn_seq,
            task: item.task,
            resume_record,
            native_resume: item.native_resume,
            timeout_secs: item.timeout_secs,
        },
        record,
        launch,
        cancellation,
    };
    (planned, previous.map(|entry| (handle, entry)))
}

async fn rollback_claimed(shared: &ControlShared, claimed: ClaimedAssignments) {
    {
        let mut state = shared.state.lock().await;
        for planned in &claimed.planned {
            state.assignments.remove(&planned.spec.handle);
        }
        for (handle, entry) in claimed.replaced_entries {
            state.assignments.insert(handle, entry);
        }
    }
    shared.notify_changed();
}

struct StartupFailureContext<'a> {
    shared: &'a Arc<ControlShared>,
    active: &'a ActiveContext,
    spec: &'a AssignmentSpec,
    launch: &'a AssignmentLaunch,
    cancellation: &'a tokio_util::sync::CancellationToken,
    started: std::time::Instant,
    timeout_hit: Arc<std::sync::atomic::AtomicBool>,
    startup_timed_out: bool,
    failure: crate::orchestration::assignment::StartupFailure,
}

fn spawn_assignment_task(
    shared: Arc<ControlShared>,
    active: ActiveContext,
    spec: AssignmentSpec,
    launch: AssignmentLaunch,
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
        let (opened, startup_timed_out) = match Box::pin(tokio::time::timeout(
            std::time::Duration::from_secs(60),
            opening,
        ))
        .await
        {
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
                finish_startup_failure(StartupFailureContext {
                    shared: &shared,
                    active: &active,
                    spec: &spec,
                    launch: &launch,
                    cancellation: &cancellation,
                    started,
                    timeout_hit,
                    startup_timed_out,
                    failure,
                })
                .await;
            }
            Ok(opened) => {
                Box::pin(crate::orchestration::assignment::run_assignment(
                    crate::orchestration::assignment::AssignmentExecution {
                        shared,
                        active,
                        spec,
                        assignment_token: cancellation,
                        launch,
                        opened,
                        started,
                        timeout_hit,
                    },
                ))
                .await;
                timeout_task.abort();
            }
        };
    });
}

async fn finish_startup_failure(context: StartupFailureContext<'_>) {
    let worker = context.spec.worker.clone();
    let elapsed_ms = context
        .started
        .elapsed()
        .as_millis()
        .min(u128::from(u64::MAX)) as u64;
    let runtime_timed_out = context
        .timeout_hit
        .load(std::sync::atomic::Ordering::SeqCst);
    let cancelled = !runtime_timed_out
        && (context.failure.cancelled
            || context.cancellation.is_cancelled()
            || context.active.sender.cancellation.is_cancelled());
    let detail = if runtime_timed_out {
        format!(
            "worker '{worker}' timed out after {} seconds",
            context.spec.timeout_secs
        )
    } else if cancelled {
        format!("worker '{worker}' cancelled")
    } else if context.startup_timed_out {
        format!(
            "child '{worker}' failed to start within 60s: {:#}",
            context.failure.error
        )
    } else {
        format!(
            "child '{worker}' failed to start: {:#}",
            context.failure.error
        )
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
    } else if context.startup_timed_out {
        Some(acpc_protocol::orchestration::SubagentFailureClass::Timeout)
    } else {
        Some(crate::orchestration::assignment::classify_subagent_error(
            &context.failure.error,
        ))
    };
    crate::orchestration::assignment::finalize_assignment(
        crate::orchestration::assignment::FinalizeAssignmentRequest {
            shared: context.shared,
            active: context.active,
            worker: &worker,
            spawn_seq: context.spec.spawn_seq,
            projection_id: &context.spec.handle,
            launch: context.launch,
            model_id: context.launch.model_id.as_deref(),
            effort: context.launch.effort.as_deref(),
            native_session_id: None,
            elapsed_ms,
            status,
            failure_class,
            report: crate::orchestration::messages::bounded_report(&detail),
        },
    )
    .await;
}
