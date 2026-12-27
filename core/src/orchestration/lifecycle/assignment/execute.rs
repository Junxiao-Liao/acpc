use super::{
    ActiveContext, Arc, AssignmentFailure, AssignmentLaunch, AssignmentOutcomeStatus,
    AssignmentSpec, ChildSession, ContextRelief, ControlShared, DriverError, FallbackDirective,
    FinalizeAssignmentRequest, FutureExt, Instant, JoinProgress, OnceLock, ParentReviewRouter,
    ProjectionSender, SubagentFailureClass, UnreadableDelegations, WorkingTurn, child_meta,
    classify_driver_error, classify_subagent_error, collect_answer, continuation_prompt,
    enrich_driver_error, error_prompt, finalize_assignment, parse_fallback, redact_text,
    results_prompt, text_beside_operations,
};
use crate::approvals::review_routing::DecisionReviewRouter;
use crate::orchestration::answer::{Answer, AnswerCollection};
use crate::orchestration::control::SubagentControl;
use crate::orchestration::permission::ToolLimits;
use crate::orchestration::policy::cancelled_report;
use crate::research::{ResearchLead, ResearchRole};
use crate::turn_queue::{Cancellation, CancellationOrigin};
use std::ops::ControlFlow;

pub(crate) struct AssignmentExecution {
    pub shared: Arc<ControlShared>,
    pub active: ActiveContext,
    pub spec: AssignmentSpec,
    pub cancellation: Cancellation,
    pub launch: AssignmentLaunch,
    pub child: ChildSession,
    pub started: Instant,
    pub timeout_hit: Arc<OnceLock<String>>,
    pub turn: Arc<WorkingTurn>,
}

pub(crate) async fn run_assignment(execution: AssignmentExecution) {
    let AssignmentExecution {
        shared,
        active,
        spec,
        cancellation,
        launch,
        mut child,
        started,
        timeout_hit,
        turn,
    } = execution;
    let worker = spec.worker.clone();
    let spawn_seq = spec.spawn_seq;
    let projection_id = spec.handle.clone();
    let first_native_session_id = child.native_session_id().map(str::to_owned);
    let execution =
        std::panic::AssertUnwindSafe(Box::pin(execute_assignment(ExecuteAssignmentRequest {
            shared: Arc::clone(&shared),
            active: &active,
            worker: &worker,
            projection_id: &projection_id,
            task: &spec.task,
            cancellation: &cancellation,
            child: &mut child,
            turn: &turn,
            launch: &launch,
        })))
        .catch_unwind()
        .await;
    let model_id = child.model_id.clone();
    let effort = child.effort.clone();
    let native_session_id = child
        .native_session_id()
        .map(str::to_owned)
        .or(first_native_session_id);
    child
        .control
        .cancel_children(CancellationOrigin::ParentTurnEnded)
        .await;
    if let (Some(broker), Some(native)) = (active.sender.broker.as_ref(), child.native.as_ref()) {
        broker.forget_closed_worker(native.scope).await;
    }
    shared.close_in_background(&projection_id, child).await;
    turn.finish();
    let elapsed_ms = started.elapsed().as_millis().min(u128::from(u64::MAX)) as u64;
    let time_is_over = timeout_hit.get();
    let cancelled = time_is_over.is_none() && (cancellation.is_cancelled());
    let failed = |class, report: String| {
        let failure = AssignmentFailure::of_task(class, &report);
        (AssignmentOutcomeStatus::Failed, Some(failure), report)
    };
    let (status, failure, report) = if let Some(report) = time_is_over {
        failed(SubagentFailureClass::Timeout, report.clone())
    } else if cancelled {
        let report = cancelled_report(&worker, cancellation.origin());
        let failure = AssignmentFailure::of_task(SubagentFailureClass::Cancelled, &report);
        (AssignmentOutcomeStatus::Cancelled, Some(failure), report)
    } else {
        match execution {
            Ok(Ok(report)) => (AssignmentOutcomeStatus::Done, None, report),
            Ok(Err(error)) => (
                AssignmentOutcomeStatus::Failed,
                Some(classify_subagent_error(&error)),
                format!("{error:#}"),
            ),
            Err(_) => failed(
                SubagentFailureClass::TransientCrash,
                "assignment task panicked".to_owned(),
            ),
        }
    };
    finalize_assignment(FinalizeAssignmentRequest {
        shared: &shared,
        active: &active,
        worker: &worker,
        spawn_seq,
        projection_id: &projection_id,
        launch: &launch,
        model_id: model_id.as_deref(),
        effort: effort.as_deref(),
        native_session_id: native_session_id.as_deref(),
        cancellation: &cancellation,
        elapsed_ms,
        status,
        failure,
        report,
    })
    .await;
}

struct ExecuteAssignmentRequest<'a> {
    shared: Arc<ControlShared>,
    active: &'a ActiveContext,
    worker: &'a str,
    projection_id: &'a str,
    task: &'a str,
    cancellation: &'a Cancellation,
    child: &'a mut ChildSession,
    turn: &'a Arc<WorkingTurn>,
    launch: &'a AssignmentLaunch,
}

async fn execute_assignment(request: ExecuteAssignmentRequest<'_>) -> anyhow::Result<String> {
    let ExecuteAssignmentRequest {
        shared,
        active,
        worker,
        projection_id,
        task,
        cancellation,
        child,
        turn,
        launch,
    } = request;
    let result = Box::pin(run_child_prompt(
        &mut *child,
        active,
        task,
        (turn, launch),
        shared,
        projection_id,
    ))
    .await;
    match result {
        Ok(answer) if !cancellation.is_cancelled() => Ok(answer),
        Ok(_) => anyhow::bail!("worker '{worker}' cancelled"),
        Err(error) => {
            let secrets = child_secrets(child);
            let detail = redact_text(&format!("{error:#}"), &secrets);
            match enrich_driver_error(&error, detail.clone()) {
                Some(enriched) => Err(enriched),
                None => anyhow::bail!(detail),
            }
        }
    }
}

pub(crate) async fn run_child_prompt(
    child: &mut ChildSession,
    active: &ActiveContext,
    task: &str,
    (turn, launch): (&Arc<WorkingTurn>, &AssignmentLaunch),
    parent_control: Arc<ControlShared>,
    assignment_handle: &str,
) -> anyhow::Result<String> {
    let mut assignment_sender = active.sender.clone();
    assignment_sender.cancellation = turn.cancellation.clone();
    assignment_sender.signs_of_life = turn.signs_of_life.clone();
    let generation = child
        .control
        .activate(
            active.config.clone(),
            child.projection_id.clone(),
            child.tier,
            assignment_sender.clone(),
        )
        .await;
    crate::orchestration::root_turn::seed_recovered_outcomes(
        &child.control,
        &active.config,
        (child.tier, &child.projection_id),
        generation,
        &assignment_sender,
    )
    .await;
    let result = Box::pin(execute_child_prompt(ChildPromptContext {
        child: &mut *child,
        active,
        task,
        turn,
        launch,
        parent_control,
        assignment_handle,
        assignment_sender: &assignment_sender,
        generation,
    }))
    .await;
    child.control.deactivate().await;
    result
}

struct ChildPromptContext<'a> {
    child: &'a mut ChildSession,
    active: &'a ActiveContext,
    task: &'a str,
    turn: &'a Arc<WorkingTurn>,
    launch: &'a AssignmentLaunch,
    parent_control: Arc<ControlShared>,
    assignment_handle: &'a str,
    assignment_sender: &'a ProjectionSender,
    generation: uuid::Uuid,
}

async fn execute_child_prompt(context: ChildPromptContext<'_>) -> anyhow::Result<String> {
    let ChildPromptContext {
        child,
        active,
        task,
        turn,
        launch,
        parent_control,
        assignment_handle,
        assignment_sender,
        generation,
    } = context;
    let mut prompt = child.prompt_for_task(task)?;
    let review_router = parent_review_router(
        active,
        child,
        Arc::clone(&parent_control),
        assignment_handle,
    );
    let seat = child.control.shared().research_seat().cloned();
    let lead_seat = seat.as_ref().filter(|seat| seat.role == ResearchRole::Lead);
    let watched_tools = seat
        .as_ref()
        .and_then(|seat| seat.watching_tools_of(&turn.opening.worker));
    let mut join_progress = JoinProgress::default();
    let mut applied_policy = current_policy(assignment_sender).await;
    let mut unreadable = UnreadableDelegations::default();
    let mut relief = ContextRelief::new(active, launch, turn);
    loop {
        turn.resume().await;
        let meta = child_meta(child);
        let secrets = child_secrets(child);
        let native = child
            .native
            .as_mut()
            .ok_or_else(|| anyhow::anyhow!("orchestrated child is closed"))?;
        let limits = child.control.shared().tool_limits().cloned();
        if limits.is_none() {
            refresh_policy_mode(native, assignment_sender, &mut applied_policy).await?;
        }
        let answer = answer_unless_stopped(
            turn,
            limits.as_deref(),
            AnswerCollection {
                session: native,
                prompt: &prompt,
                scope: &child.projection_id,
                sender: assignment_sender,
                cancellation: turn.cancellation.child_token(),
                meta: &meta,
                secrets,
                fallback_enabled: child.fallback_enabled,
                review_router: review_router.clone(),
                steering: None,
                research: watched_tools.clone(),
            },
        )
        .await?;
        let answer = match answer {
            WorkerAnswer::Complete(answer) => answer,
            WorkerAnswer::ContextIsFull(failure) => {
                prompt = Box::pin(relief.after_overflow(child, &failure)).await?;
                continue;
            }
        };
        if let Some(seat) = lead_seat {
            let draft = text_beside_operations(&answer.text);
            seat.handle.keep_draft(draft).await;
        }
        let operated_by_text = child.fallback_enabled.then_some(&child.control);
        let next = match answer_operations(operated_by_text, &answer.text, &mut unreadable).await? {
            Some(next) => Some(next),
            None => Box::pin(continuation_of(child, generation, &mut join_progress, turn)).await?,
        };
        if let Some(next) = next {
            prompt = Box::pin(relief.before_next_prompt(child, next)).await?;
            continue;
        }
        let Some(seat) = lead_seat else {
            return answer.into_report();
        };
        let lead = ResearchLead {
            run: &parent_control,
            active,
            turn,
            harness_id: &child.harness_id,
            model_id: child.model_id.as_deref(),
        };
        match Box::pin(lead.answered(&seat.handle, answer)).await? {
            ControlFlow::Continue(next) => {
                prompt = Box::pin(relief.before_next_prompt(child, next)).await?;
            }
            ControlFlow::Break(text) => return Ok(text),
        }
    }
}

fn child_secrets(child: &ChildSession) -> Vec<String> {
    vec![
        child.control.token().to_owned(),
        child.control.endpoint().location,
    ]
}

async fn current_policy(
    sender: &ProjectionSender,
) -> Option<acpc_protocol::approval_mode::ApprovalPolicy> {
    match sender.broker.as_ref() {
        Some(broker) => Some(broker.policy().await),
        None => None,
    }
}

enum WorkerAnswer {
    Complete(Answer),
    ContextIsFull(anyhow::Error),
}

async fn answer_unless_stopped(
    turn: &WorkingTurn,
    limits: Option<&ToolLimits>,
    request: AnswerCollection<'_>,
) -> anyhow::Result<WorkerAnswer> {
    let stop = request.cancellation.clone();
    let answering = Box::pin(collect_answer(request));
    tokio::pin!(answering);
    let (answer, stalled) = tokio::select! {
        biased;
        answer = &mut answering => (answer, false),
        _ = turn.stalled_with_full_context() => {
            stop.cancel();
            (answering.await, true)
        }
        report = limits_broken(limits) => {
            stop.cancel();
            let _ = answering.await;
            return Err(DriverError::ProtocolViolation(report).into());
        }
    };
    match answer {
        Ok(answer) => Ok(WorkerAnswer::Complete(answer)),
        Err(failure) if turn.cancellation.is_cancelled() => Err(failure),
        Err(failure) if stalled || context_is_full(&failure) => {
            Ok(WorkerAnswer::ContextIsFull(failure))
        }
        Err(failure) => Err(failure),
    }
}

async fn continuation_of(
    child: &ChildSession,
    generation: uuid::Uuid,
    join_progress: &mut JoinProgress,
    turn: &Arc<WorkingTurn>,
) -> anyhow::Result<Option<String>> {
    Box::pin(continuation_prompt(
        &child.control,
        &child.projection_id,
        generation,
        join_progress,
        &turn.cancellation,
        Some(turn),
    ))
    .await
}

async fn limits_broken(limits: Option<&ToolLimits>) -> String {
    match limits {
        Some(limits) => limits.until_broken().await,
        None => std::future::pending().await,
    }
}

fn context_is_full(failure: &anyhow::Error) -> bool {
    matches!(
        classify_driver_error(failure),
        Some(DriverError::ContextLengthExceeded(_))
    )
}

async fn answer_operations(
    operated_by_text: Option<&SubagentControl>,
    answer: &str,
    unreadable: &mut UnreadableDelegations,
) -> anyhow::Result<Option<String>> {
    let Some(control) = operated_by_text else {
        return Ok(None);
    };
    match unreadable.answer_to(parse_fallback(answer)) {
        FallbackDirective::None => Ok(None),
        FallbackDirective::Error(error) => error_prompt(&error).map(Some),
        FallbackDirective::Delegate(actions) => {
            let results =
                crate::orchestration::operations::invoke_batch(control.shared(), actions).await;
            results_prompt(&results).map(Some)
        }
    }
}

fn parent_review_router(
    active: &ActiveContext,
    child: &ChildSession,
    parent_control: Arc<ControlShared>,
    assignment_handle: &str,
) -> Option<Arc<dyn DecisionReviewRouter>> {
    if active.is_research_run() {
        return None;
    }
    Some(Arc::new(ParentReviewRouter {
        shared: parent_control,
        assignment_handle: assignment_handle.to_owned(),
        parent_scope: active.scope.clone(),
        generation: active.generation,
        worker: child.worker_name.clone(),
    }))
}

async fn refresh_policy_mode(
    native: &mut crate::session::Session,
    assignment_sender: &ProjectionSender,
    applied_policy: &mut Option<acpc_protocol::approval_mode::ApprovalPolicy>,
) -> anyhow::Result<()> {
    let Some(broker) = assignment_sender.broker.as_ref() else {
        return Ok(());
    };
    let current = broker.policy().await;
    if Some(current) != *applied_policy {
        native.set_mode(current.as_str()).await?;
        *applied_policy = Some(current);
    }
    Ok(())
}
