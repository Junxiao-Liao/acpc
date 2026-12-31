use super::board_membership::{announce_members, board_for};
use super::delegate_handle::{AssignmentReservation, assignment_handle, check_claim_limits};
use super::{
    ActiveContext, Arc, AssignmentEntry, AssignmentLaunch, AssignmentLifecycle, AssignmentSpec,
    ControlShared, ControlState, DelegateOutput, DelegatedTask, HashSet, STATUS_RUNNING,
    SubagentAssignmentRecord, label_beside, normalize_worker, now_ms, output, sanitize_task,
};
use crate::local_events::boards::StartedAssignment;
use crate::orchestration::assignment::{
    AssignmentStart, ResolvedLaunch, offered_candidates, resolve_downstream_assignment,
    spawn_assignment,
};
use crate::orchestration::policy::queue_note;
use crate::orchestration::projection::ProjectionMeta;
use crate::research::{AddedText, ResearchHandle, time_nearly_up};
use crate::turn_queue::Cancellation;
use acpc_protocol::orchestration::{SubagentDescriptor, ToolRights};

pub(crate) struct PreparedAssignment {
    pub(super) requested_label: Option<String>,
    task: String,
    stored_task: String,
    pub(super) resume_record: Option<SubagentAssignmentRecord>,
    timeout_secs: u64,
    launch: AssignmentLaunch,
    tool_rights: ToolRights,
    pub(super) board: Option<String>,
    note: Option<String>,
}

impl PreparedAssignment {
    pub(crate) fn new(
        label: String,
        task: String,
        timeout_secs: u64,
        launch: AssignmentLaunch,
    ) -> Self {
        Self {
            requested_label: Some(label),
            stored_task: task.clone(),
            task,
            resume_record: None,
            timeout_secs,
            launch,
            tool_rights: ToolRights::default(),
            board: None,
            note: None,
        }
    }
}

struct PlannedAssignment {
    spec: AssignmentSpec,
    record: SubagentAssignmentRecord,
    launch: AssignmentLaunch,
    cancellation: Cancellation,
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
    active
        .config
        .slots
        .read_saved_limits(&active.config.store)
        .await;
    let mut prepared = Vec::with_capacity(tasks.len());
    let mut resume_handles = HashSet::new();
    for item in tasks {
        prepared.push(prepare_assignment(&shared, &active, item, &mut resume_handles).await?);
    }
    output(Box::pin(start_assignments(&shared, &active, prepared)).await?)
}

pub(crate) async fn start_assignments(
    shared: &Arc<ControlShared>,
    active: &ActiveContext,
    prepared: Vec<PreparedAssignment>,
) -> Result<DelegateOutput, String> {
    let mut notes: Vec<String> = Vec::new();
    for note in prepared.iter().filter_map(|item| item.note.as_ref()) {
        if !notes.contains(note) {
            notes.push(note.clone());
        }
    }
    let claimed = claim_assignments(shared, active, prepared).await?;
    let started = claimed
        .planned
        .iter()
        .map(|planned| StartedAssignment {
            record: planned.record.clone(),
            tool_rights: planned.spec.tool_rights.clone(),
            board: planned.spec.board.clone(),
        })
        .collect::<Vec<_>>();
    let saved = active
        .config
        .store
        .start_subagent_assignments(started)
        .await;
    let joined = match saved {
        Ok(joined) => joined,
        Err(error) => {
            rollback_claimed(shared, claimed).await;
            return Err(format!(
                "subagent assignment ledger unavailable; delegation was not started: {error:#}"
            ));
        }
    };
    enter_boards(shared, active, &claimed.planned);
    notes.extend(announce_members(active, joined).await?);
    let started = start_or_queue(shared, active, claimed.planned, notes).await?;
    shared.notify_changed();
    Ok(started)
}

async fn start_or_queue(
    shared: &Arc<ControlShared>,
    active: &ActiveContext,
    planned: Vec<PlannedAssignment>,
    mut notes: Vec<String>,
) -> Result<DelegateOutput, String> {
    let mut delegated = Vec::with_capacity(planned.len());
    let mut full_limits = Vec::new();
    for assignment in planned {
        let PlannedAssignment {
            spec,
            launch,
            cancellation,
            ..
        } = assignment;
        let (ticket, queued) = active
            .config
            .slots
            .enter(launch.counted_agent())
            .await
            .map_err(|_| "subagent delegation is shutting down".to_owned())?;
        let state = if let Some(queued) = &queued {
            if !full_limits.contains(&queued.limit) {
                full_limits.push(queued.limit.clone());
            }
            AssignmentLifecycle::Queued
        } else {
            AssignmentLifecycle::Starting
        };
        shared.set_assignment_state(&spec.handle, state).await;
        delegated.push(SubagentDescriptor {
            handle: spec.handle.clone(),
            label: label_beside(&spec.handle, &spec.worker),
            candidate: launch.shown_candidate(),
            state,
        });
        spawn_assignment(
            Arc::clone(shared),
            active.clone(),
            AssignmentStart {
                spec,
                launch,
                cancellation,
                ticket,
                queued,
            },
        );
    }
    if !full_limits.is_empty() {
        let offered = offered_candidates(active).await;
        notes.push(queue_note(&full_limits, &offered).map_err(|error| format!("{error:#}"))?);
    }
    let note = (!notes.is_empty()).then(|| notes.join("\n"));
    Ok(DelegateOutput { delegated, note })
}

pub(super) async fn prepare_assignment(
    shared: &ControlShared,
    active: &ActiveContext,
    item: DelegatedTask,
    resume_handles: &mut HashSet<String>,
) -> Result<PreparedAssignment, String> {
    let requested_rights = item.tool_rights()?;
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
        .min(acpc_protocol::orchestration::DELEGATION_MAX_TIMEOUT_SECS);
    let timeout_secs = match active.led_research() {
        Some(research) => {
            let left = time_for_new_research(research)?;
            if timeout_secs == 0 {
                left
            } else {
                timeout_secs.min(left)
            }
        }
        None => timeout_secs,
    };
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
            if !record.terminal() {
                return Err(format!("child handle '{handle}' is still running"));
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
    let board = board_for(shared, active, item.board, resume_record.as_ref()).await?;
    let tool_rights = shared.tool_rights().narrowed_by(&requested_rights);
    let tool_rights = match &resume_record {
        Some(record) => active
            .config
            .store
            .load_subagent_tool_rights(&record.handle)
            .await
            .map_err(|_| "subagent assignment ledger unavailable".to_owned())?
            .narrowed_by(&tool_rights),
        None => tool_rights,
    };
    let ResolvedLaunch { launch, note } =
        resolve_downstream_assignment(active, item.candidate.as_deref(), resume_record.as_ref())
            .await?;
    let (task, stored_task) = match (resume_record.as_ref(), guidance) {
        (Some(record), guidance) => {
            let task = match guidance {
                Some(guidance) => guidance,
                None if record.resumable() => {
                    crate::orchestration::policy::resume_default_guidance()
                        .map_err(|_| "failed to render subagent resume guidance".to_owned())?
                }
                None => return Err("completed handle requires 'task'".to_owned()),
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
        timeout_secs,
        launch,
        tool_rights,
        board,
        note,
    })
}

fn time_for_new_research(research: &ResearchHandle) -> Result<u64, String> {
    match research.seconds_left_for_new_work() {
        0 => Err(time_nearly_up().unwrap_or_else(|error| format!("{error:#}"))),
        seconds => Ok(seconds),
    }
}

async fn claim_assignments(
    shared: &ControlShared,
    active: &ActiveContext,
    prepared: Vec<PreparedAssignment>,
) -> Result<ClaimedAssignments, String> {
    let timestamp = now_ms().map_err(|_| "system clock unavailable".to_owned())?;
    loop {
        let (known_handles, mut next_spawn_seq) = {
            let state = shared.state.lock().await;
            check_claim_limits(&state, active, &prepared)?;
            (
                state.assignments.keys().cloned().collect::<HashSet<_>>(),
                state.next_spawn_seq,
            )
        };
        let mut reserved_handles = HashSet::with_capacity(prepared.len());
        let mut reservations = Vec::with_capacity(prepared.len());
        for item in &prepared {
            let (spawn_seq, advance_spawn_seq) = match item.resume_record.as_ref() {
                Some(record) if record.spawn_seq > 0 => (record.spawn_seq, false),
                _ => {
                    next_spawn_seq += 1;
                    (next_spawn_seq, true)
                }
            };
            let handle =
                assignment_handle(active, &known_handles, &reserved_handles, item, spawn_seq)
                    .await?;
            if item.resume_record.is_none() {
                reserved_handles.insert(handle.clone());
            }
            reservations.push(AssignmentReservation {
                handle,
                spawn_seq,
                advance_spawn_seq,
            });
        }
        let mut state = shared.state.lock().await;
        check_claim_limits(&state, active, &prepared)?;
        let collided = reserved_handles
            .iter()
            .any(|handle| state.assignments.contains_key(handle));
        if collided {
            continue;
        }
        let mut planned = Vec::with_capacity(prepared.len());
        let mut replaced_entries = Vec::new();
        for (item, reservation) in prepared.into_iter().zip(reservations) {
            let (assignment, replaced) =
                plan_assignment(&mut state, active, item, reservation, timestamp);
            planned.push(assignment);
            if let Some(replaced) = replaced {
                replaced_entries.push(replaced);
            }
        }
        return Ok(ClaimedAssignments {
            planned,
            replaced_entries,
        });
    }
}

fn plan_assignment(
    state: &mut ControlState,
    active: &ActiveContext,
    item: PreparedAssignment,
    reservation: AssignmentReservation,
    timestamp: i64,
) -> (PlannedAssignment, Option<(String, AssignmentEntry)>) {
    let AssignmentReservation {
        handle,
        spawn_seq,
        advance_spawn_seq,
    } = reservation;
    let launch = item.launch;
    if advance_spawn_seq {
        state.next_spawn_seq = spawn_seq;
    }
    let mut resume_record = item.resume_record;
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
        .unwrap_or_else(|| handle.clone());
    let cancellation = active.sender.cancellation.child();
    let meta = ProjectionMeta::child(&active.scope, launch.tier, &worker, spawn_seq)
        .with_execution(
            &launch.harness_id,
            launch.model_id.as_deref(),
            launch.effort.as_deref(),
        );
    let previous = state.assignments.insert(
        handle.clone(),
        AssignmentEntry {
            handle: handle.clone(),
            worker: worker.clone(),
            candidate: launch.shown_candidate(),
            parent_scope: active.scope.clone(),
            generation: active.generation,
            state: AssignmentLifecycle::Starting,
            cancellation: cancellation.clone(),
            follow_up: Arc::new(AddedText::new_subagent_message()),
            steer_tx: None,
            meta,
            outcome: None,
            outcome_consumed: false,
            reviews: Default::default(),
            open_reviews: Default::default(),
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
        candidate: Some(launch.candidate.clone()),
        native_session_id: resume_record
            .as_ref()
            .filter(|record| record.harness_id == launch.harness_id)
            .and_then(|record| record.native_session_id.clone()),
        task_text: item.stored_task.clone(),
        attempt,
        status: STATUS_RUNNING.to_owned(),
        failure_kind: None,
        last_summary: None,
        outcome_consumed: false,
        created_at_ms: timestamp,
        updated_at_ms: timestamp,
        ended_at_ms: None,
        elapsed_ms: None,
    };
    let planned = PlannedAssignment {
        spec: AssignmentSpec {
            handle: handle.clone(),
            worker,
            spawn_seq,
            task: item.task,
            resume_record,
            timeout_secs: item.timeout_secs,
            tool_rights: item.tool_rights,
            board: item.board,
        },
        record,
        launch,
        cancellation,
    };
    (planned, previous.map(|entry| (handle, entry)))
}

fn enter_boards(
    shared: &Arc<ControlShared>,
    active: &ActiveContext,
    planned: &[PlannedAssignment],
) {
    let Some(boards) = &active.config.boards else {
        return;
    };
    for assignment in planned
        .iter()
        .filter(|planned| planned.spec.board.is_some())
    {
        boards.worker_started(&assignment.spec.handle, shared);
    }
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
