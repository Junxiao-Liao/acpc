use std::sync::atomic::AtomicUsize;

use super::{
    ActiveContext, Arc, AssignmentExecution, AssignmentFailure, AssignmentLaunch,
    AssignmentOutcomeStatus, AssignmentSpec, ControlShared, Duration, FinalizeAssignmentRequest,
    Instant, NO_SIGN_OF_LIFE_MINUTES, OnceLock, StartupFailure, SubagentFailureClass, TimeLimits,
    WorkingTurn, classify_subagent_error, finalize_assignment, open_assignment, opening_projection,
    publish_state, publish_task, run_assignment,
};
use crate::orchestration::concurrency::{QueuedTurn, SlotTicket, WorkClock};
use crate::orchestration::projection::queued_state;
use crate::research::ResearchRole;

struct StartupFailureContext<'a> {
    shared: &'a Arc<ControlShared>,
    active: &'a ActiveContext,
    spec: &'a AssignmentSpec,
    launch: &'a AssignmentLaunch,
    cancellation: &'a tokio_util::sync::CancellationToken,
    started: Instant,
    timeout_hit: Arc<OnceLock<String>>,
    failure: StartupFailure,
}

pub(crate) struct AssignmentStart {
    pub spec: AssignmentSpec,
    pub launch: AssignmentLaunch,
    pub cancellation: tokio_util::sync::CancellationToken,
    pub ticket: SlotTicket,
    pub queued: Option<QueuedTurn>,
}

pub(crate) fn spawn_assignment(
    shared: Arc<ControlShared>,
    active: ActiveContext,
    start: AssignmentStart,
) {
    tokio::spawn(Box::pin(start_assignment(shared, active, start)));
}

async fn start_assignment(
    shared: Arc<ControlShared>,
    active: ActiveContext,
    start: AssignmentStart,
) {
    let AssignmentStart {
        spec,
        launch,
        cancellation,
        ticket,
        queued,
    } = start;
    let opening = opening_projection(&active, &spec, &launch);
    let state = queued.as_ref().map_or_else(
        || serde_json::json!({"state":"running"}),
        |queued| queued_state(&queued.limit),
    );
    publish_state(&active, &opening, state).await;
    publish_task(&active, &opening, &spec.task).await;
    let turn = Arc::new(WorkingTurn {
        shared: Arc::clone(&shared),
        active: active.clone(),
        opening: opening.clone(),
        ticket,
        cancellation: cancellation.clone(),
        clock: match active.research_seat_for(launch.tier) {
            Some(seat) if seat.role == ResearchRole::Lead => seat.handle.clock,
            _ => WorkClock::new(),
        },
        open_decisions: AtomicUsize::new(0),
        signs_of_life: active.sender.signs_of_life.of_new_worker(),
    });
    let time_is_over = format!("timed out after {} seconds", spec.timeout_secs);
    let mut time_limits = TimeLimits::new(cancellation.clone(), active.sender.cancellation.clone());
    let waited_for_slot = queued.is_some();
    if let Some(queued) = queued {
        turn.wait_to_start(queued).await;
    }
    let waited_for_candidate = turn.wait_for_candidate(&launch.counted_agent()).await;
    let was_queued = waited_for_slot || waited_for_candidate;
    let started = Instant::now();
    if spec.timeout_secs > 0 {
        let limit = Duration::from_secs(spec.timeout_secs);
        time_limits.end_assignment_after(turn.clock.time_used_up(limit), time_is_over);
    }
    time_limits.end_assignment_after(
        no_sign_of_life(Arc::clone(&turn)),
        format!("no sign of life for {NO_SIGN_OF_LIFE_MINUTES} minutes"),
    );
    let timeout_hit = Arc::clone(&time_limits.hit);
    let opened = if was_queued && cancellation.is_cancelled() {
        Err(StartupFailure::cancelled())
    } else {
        if was_queued {
            publish_state(&active, &opening, serde_json::json!({"state":"running"})).await;
        }
        Box::pin(open_assignment(
            Arc::clone(&shared),
            active.clone(),
            &spec,
            &launch,
            &turn,
        ))
        .await
    };
    match opened {
        Err(failure) => {
            drop(time_limits);
            turn.finish();
            finish_startup_failure(StartupFailureContext {
                shared: &shared,
                active: &active,
                spec: &spec,
                launch: &launch,
                cancellation: &cancellation,
                started,
                timeout_hit,
                failure,
            })
            .await;
        }
        Ok(opened) => {
            Box::pin(run_assignment(AssignmentExecution {
                shared,
                active,
                spec,
                assignment_token: cancellation,
                launch,
                opened,
                started,
                timeout_hit,
                turn,
            }))
            .await;
        }
    }
}

async fn no_sign_of_life(turn: Arc<WorkingTurn>) {
    turn.no_sign_of_life_for(Duration::from_mins(NO_SIGN_OF_LIFE_MINUTES))
        .await;
}

async fn finish_startup_failure(context: StartupFailureContext<'_>) {
    let worker = context.spec.worker.clone();
    let elapsed_ms = context
        .started
        .elapsed()
        .as_millis()
        .min(u128::from(u64::MAX)) as u64;
    let time_is_over = context.timeout_hit.get();
    let cancelled = time_is_over.is_none()
        && (context.failure.cancelled
            || context.cancellation.is_cancelled()
            || context.active.sender.cancellation.is_cancelled());
    let detail = if let Some(report) = time_is_over {
        report.clone()
    } else if cancelled {
        format!("worker '{worker}' cancelled")
    } else {
        format!("failed to start: {:#}", context.failure.error)
    };
    let status = if cancelled {
        AssignmentOutcomeStatus::Cancelled
    } else {
        AssignmentOutcomeStatus::Failed
    };
    let failure = if time_is_over.is_some() {
        AssignmentFailure::of_task(SubagentFailureClass::Timeout, &detail)
    } else if cancelled {
        AssignmentFailure::of_task(SubagentFailureClass::Cancelled, &detail)
    } else {
        classify_subagent_error(&context.failure.error)
    };
    finalize_assignment(FinalizeAssignmentRequest {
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
        failure: Some(failure),
        report: detail,
    })
    .await;
}
