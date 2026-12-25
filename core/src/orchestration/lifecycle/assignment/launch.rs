use super::{
    ActiveContext, Arc, AssignmentExecution, AssignmentLaunch, AssignmentOutcomeStatus,
    AssignmentSpec, AtomicBool, ControlShared, Duration, FinalizeAssignmentRequest, Instant,
    Ordering, StartupFailure, SubagentFailureClass, bounded_report, classify_subagent_error,
    finalize_assignment, open_assignment, run_assignment, start_timeout_watch,
};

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

pub(crate) fn spawn_assignment(
    shared: Arc<ControlShared>,
    active: ActiveContext,
    spec: AssignmentSpec,
    launch: AssignmentLaunch,
    cancellation: tokio_util::sync::CancellationToken,
) {
    tokio::spawn(async move {
        let started = Instant::now();
        let (timeout_hit, timeout_task) = start_timeout_watch(
            spec.timeout_secs,
            cancellation.clone(),
            active.sender.cancellation.clone(),
        );
        let opening = open_assignment(
            Arc::clone(&shared),
            active.clone(),
            &spec,
            &launch,
            cancellation.clone(),
        );
        let (opened, startup_timed_out) =
            match Box::pin(tokio::time::timeout(Duration::from_secs(60), opening)).await {
                Ok(opened) => (opened, false),
                Err(_) => (
                    Err(StartupFailure {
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
                Box::pin(run_assignment(AssignmentExecution {
                    shared,
                    active,
                    spec,
                    assignment_token: cancellation,
                    launch,
                    opened,
                    started,
                    timeout_hit,
                }))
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
