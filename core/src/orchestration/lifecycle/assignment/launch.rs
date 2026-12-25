use std::sync::atomic::AtomicUsize;

use super::{
    ActiveContext, Arc, AssignmentExecution, AssignmentLaunch, AssignmentOutcomeStatus,
    AssignmentSpec, AtomicBool, ControlShared, Duration, FinalizeAssignmentRequest, Instant,
    OpenedAssignment, Ordering, StartupFailure, SubagentFailureClass, TimeLimits, WorkingTurn,
    bounded_report, classify_subagent_error, finalize_assignment, open_assignment,
    opening_projection, publish_state, publish_task, run_assignment,
};
use crate::orchestration::concurrency::{QueuedTurn, SlotTicket, WorkClock};
use crate::orchestration::projection::queued_state;
use crate::research::ResearchRole;

const STARTUP_TIME_LIMIT: Duration = Duration::from_secs(60);

struct StartupFailureContext<'a> {
    shared: &'a Arc<ControlShared>,
    active: &'a ActiveContext,
    spec: &'a AssignmentSpec,
    launch: &'a AssignmentLaunch,
    cancellation: &'a tokio_util::sync::CancellationToken,
    started: Instant,
    timeout_hit: Arc<AtomicBool>,
    startup_timed_out: bool,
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
    });
    let mut time_limits = TimeLimits::new(cancellation.clone(), active.sender.cancellation.clone());
    if let Some(research) = active.led_research() {
        time_limits.end_assignment_after(research.new_work_over());
    }
    let was_queued = queued.is_some();
    if let Some(queued) = queued {
        turn.wait_to_start(queued).await;
    }
    let started = Instant::now();
    time_limits.end_assignment_after(
        turn.clock
            .time_used_up(Duration::from_secs(spec.timeout_secs)),
    );
    let timeout_hit = Arc::clone(&time_limits.hit);
    let (opened, startup_timed_out) = if was_queued && cancellation.is_cancelled() {
        (Err(StartupFailure::cancelled()), false)
    } else {
        if was_queued {
            publish_state(&active, &opening, serde_json::json!({"state":"running"})).await;
        }
        open_in_time(&shared, &active, &spec, &launch, &turn).await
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
                startup_timed_out,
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

async fn open_in_time(
    shared: &Arc<ControlShared>,
    active: &ActiveContext,
    spec: &AssignmentSpec,
    launch: &AssignmentLaunch,
    turn: &Arc<WorkingTurn>,
) -> (Result<OpenedAssignment, StartupFailure>, bool) {
    let opening = open_assignment(Arc::clone(shared), active.clone(), spec, launch, turn);
    match Box::pin(tokio::time::timeout(STARTUP_TIME_LIMIT, opening)).await {
        Ok(opened) => (opened, false),
        Err(_) => (
            Err(StartupFailure {
                error: anyhow::anyhow!("worker startup timed out after 60 seconds"),
                cancelled: turn.cancellation.is_cancelled(),
            }),
            true,
        ),
    }
}

async fn finish_startup_failure(context: StartupFailureContext<'_>) {
    let worker = context.spec.worker.clone();
    let elapsed_ms = context
        .started
        .elapsed()
        .as_millis()
        .min(u128::from(u64::MAX)) as u64;
    let runtime_timed_out = context.timeout_hit.load(Ordering::SeqCst);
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
        AssignmentOutcomeStatus::Cancelled
    } else {
        AssignmentOutcomeStatus::Failed
    };
    let failure_class = if runtime_timed_out {
        Some(SubagentFailureClass::Timeout)
    } else if cancelled {
        Some(SubagentFailureClass::Cancelled)
    } else if context.startup_timed_out {
        Some(SubagentFailureClass::Timeout)
    } else {
        Some(classify_subagent_error(&context.failure.error))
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
        failure_class,
        report: bounded_report(&detail),
    })
    .await;
}
