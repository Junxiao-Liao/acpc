use super::{
    ActiveContext, Arc, AssignmentLaunch, AssignmentOutcomeStatus, AssignmentSpec, AtomicBool,
    ChildSession, ControlShared, DriverError, FallbackDirective, FinalizeAssignmentRequest,
    FutureExt, Instant, JoinProgress, MAX_CHILD_FALLBACK_ROUNDS, OpenedAssignment, Ordering,
    ParentReviewRouter, ProjectionSender, SubagentFailureClass, WorkingTurn, bounded_report,
    child_meta, classify_driver_error, collect_answer, continuation_prompt, enrich_driver_error,
    error_prompt, finalize_assignment, parse_fallback, redact_text, results_prompt,
    text_beside_operations,
};
use crate::approvals::review_routing::DecisionReviewRouter;
use crate::orchestration::control::SubagentControl;
use crate::research::{ResearchLead, ResearchRole};
use std::ops::ControlFlow;

pub(crate) struct AssignmentExecution {
    pub shared: Arc<ControlShared>,
    pub active: ActiveContext,
    pub spec: AssignmentSpec,
    pub assignment_token: tokio_util::sync::CancellationToken,
    pub launch: AssignmentLaunch,
    pub opened: OpenedAssignment,
    pub started: Instant,
    pub timeout_hit: Arc<AtomicBool>,
    pub turn: Arc<WorkingTurn>,
}

pub(crate) async fn run_assignment(execution: AssignmentExecution) {
    let AssignmentExecution {
        shared,
        active,
        spec,
        assignment_token,
        launch,
        opened,
        started,
        timeout_hit,
        turn,
    } = execution;
    let worker = spec.worker.clone();
    let spawn_seq = spec.spawn_seq;
    let projection_id = spec.handle.clone();
    let model_id = opened.model_id.clone();
    let effort = opened.effort.clone();
    let native_session_id = opened.native_session_id.clone();
    let mut child = opened.child;
    let execution =
        std::panic::AssertUnwindSafe(Box::pin(execute_assignment(ExecuteAssignmentRequest {
            shared: Arc::clone(&shared),
            active: &active,
            worker: &worker,
            projection_id: &projection_id,
            task: &spec.task,
            assignment_token: &assignment_token,
            child: &mut child,
            turn: &turn,
        })))
        .catch_unwind()
        .await;
    child.control.cancel_children().await;
    shared.close_in_background(&projection_id, child).await;
    turn.finish();
    let elapsed_ms = started.elapsed().as_millis().min(u128::from(u64::MAX)) as u64;
    let timed_out = timeout_hit.load(Ordering::SeqCst);
    let cancelled = !timed_out
        && (assignment_token.is_cancelled() || active.sender.cancellation.is_cancelled());
    let (status, failure_class, report) = if timed_out {
        (
            AssignmentOutcomeStatus::Failed,
            Some(SubagentFailureClass::Timeout),
            bounded_report(&format!(
                "worker '{worker}' timed out after {} seconds",
                spec.timeout_secs
            )),
        )
    } else if cancelled {
        (
            AssignmentOutcomeStatus::Cancelled,
            Some(SubagentFailureClass::Cancelled),
            bounded_report(&format!("worker '{worker}' cancelled")),
        )
    } else {
        match execution {
            Ok(Ok(report)) => (AssignmentOutcomeStatus::Done, None, bounded_report(&report)),
            Ok(Err(error)) => (
                AssignmentOutcomeStatus::Failed,
                Some(classify_subagent_error(&error)),
                bounded_report(&format!("worker '{worker}' failed: {error:#}")),
            ),
            Err(_) => (
                AssignmentOutcomeStatus::Failed,
                Some(SubagentFailureClass::TransientCrash),
                bounded_report(&format!(
                    "worker '{worker}' failed: assignment task panicked"
                )),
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
        elapsed_ms,
        status,
        failure_class,
        report,
    })
    .await;
}

pub(crate) fn classify_subagent_error(error: &anyhow::Error) -> SubagentFailureClass {
    if error.chain().any(|cause| {
        cause.downcast_ref::<std::io::Error>().is_some_and(|io| {
            matches!(
                io.kind(),
                std::io::ErrorKind::NotFound | std::io::ErrorKind::PermissionDenied
            )
        })
    }) {
        return SubagentFailureClass::FatalError;
    }
    let rendered = format!("{error:#}").to_ascii_lowercase();
    if rendered.contains("out of memory")
        || rendered
            .split(|character: char| !character.is_ascii_alphanumeric())
            .any(|part| part == "oom")
        || rendered.contains("memory allocation failed")
        || rendered.contains("cannot allocate memory")
    {
        return SubagentFailureClass::Oom;
    }
    match classify_driver_error(error) {
        Some(DriverError::HarnessDisconnected(_)) => SubagentFailureClass::TransportEof,
        Some(DriverError::HarnessCrashed(_)) => SubagentFailureClass::TransientCrash,
        Some(DriverError::TurnTimeout(_)) => SubagentFailureClass::Timeout,
        Some(DriverError::Cancelled(_)) => SubagentFailureClass::Cancelled,
        Some(DriverError::ProtocolViolation(_)) | Some(DriverError::HistoryWriteFailed(_)) => {
            SubagentFailureClass::FatalError
        }
        Some(DriverError::Transient(_)) | None => SubagentFailureClass::TransientCrash,
    }
}

struct ExecuteAssignmentRequest<'a> {
    shared: Arc<ControlShared>,
    active: &'a ActiveContext,
    worker: &'a str,
    projection_id: &'a str,
    task: &'a str,
    assignment_token: &'a tokio_util::sync::CancellationToken,
    child: &'a mut ChildSession,
    turn: &'a WorkingTurn,
}

async fn execute_assignment(request: ExecuteAssignmentRequest<'_>) -> anyhow::Result<String> {
    let ExecuteAssignmentRequest {
        shared,
        active,
        worker,
        projection_id,
        task,
        assignment_token,
        child,
        turn,
    } = request;
    let result = Box::pin(run_child_prompt(
        &mut *child,
        active,
        task,
        turn,
        shared,
        projection_id,
    ))
    .await;
    match result {
        Ok(answer) if !assignment_token.is_cancelled() => Ok(answer),
        Ok(_) => anyhow::bail!("worker '{worker}' cancelled"),
        Err(error) => {
            let secrets = vec![
                child.control.token().to_owned(),
                child.control.endpoint().location,
            ];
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
    turn: &WorkingTurn,
    parent_control: Arc<ControlShared>,
    assignment_handle: &str,
) -> anyhow::Result<String> {
    let mut assignment_sender = active.sender.clone();
    assignment_sender.cancellation = turn.cancellation.clone();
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
    turn: &'a WorkingTurn,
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
        parent_control,
        assignment_handle,
        assignment_sender,
        generation,
    } = context;
    let mut prompt = child.prompt_for_task(task)?;
    let meta = child_meta(child);
    let review_router = parent_review_router(
        active,
        child,
        Arc::clone(&parent_control),
        assignment_handle,
    );
    let native = child
        .native
        .as_mut()
        .ok_or_else(|| anyhow::anyhow!("orchestrated child is closed"))?;
    let seat = child.control.shared().research_seat().cloned();
    let lead_seat = seat.as_ref().filter(|seat| seat.role == ResearchRole::Lead);
    let watched_tools = seat
        .as_ref()
        .and_then(|seat| seat.watching_tools_of(&child.worker_name));
    let mut join_progress = JoinProgress::default();
    let mut applied_policy = match assignment_sender.broker.as_ref() {
        Some(broker) => Some(broker.policy().await),
        None => None,
    };
    let round_limit = seat.as_ref().map_or(MAX_CHILD_FALLBACK_ROUNDS, |seat| {
        seat.handle.limits.passages
    });
    let mut round = 0usize;
    loop {
        turn.resume().await;
        refresh_policy_mode(native, assignment_sender, &mut applied_policy, round).await?;
        let secrets = vec![
            child.control.token().to_owned(),
            child.control.endpoint().location,
        ];
        let answer = Box::pin(collect_answer(
            crate::orchestration::answer::AnswerCollection {
                session: &mut *native,
                prompt: &prompt,
                scope: &child.projection_id,
                sender: assignment_sender,
                meta: &meta,
                secrets: secrets.clone(),
                fallback_enabled: child.fallback_enabled,
                review_router: review_router.clone(),
                steering: None,
                research: watched_tools.clone(),
            },
        ))
        .await?;
        if let Some(seat) = lead_seat {
            let draft = text_beside_operations(&answer.text);
            seat.handle.keep_draft(draft).await;
        }
        if child.fallback_enabled
            && let Some(results) =
                answer_operations(&child.control, &answer.text, &mut round, round_limit).await?
        {
            prompt = results;
            continue;
        }
        if let Some(join) = Box::pin(continuation_prompt(
            &child.control,
            &child.projection_id,
            generation,
            &mut join_progress,
            &turn.cancellation,
            Some(turn),
        ))
        .await?
        {
            prompt = join;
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
            ControlFlow::Continue(next) => prompt = next,
            ControlFlow::Break(text) => return Ok(text),
        }
    }
}

async fn answer_operations(
    control: &SubagentControl,
    answer: &str,
    round: &mut usize,
    round_limit: usize,
) -> anyhow::Result<Option<String>> {
    let directive = parse_fallback(answer);
    if !matches!(directive, FallbackDirective::None) {
        *round += 1;
        anyhow::ensure!(*round <= round_limit, "orchestration fallback round limit");
    }
    match directive {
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
    round: usize,
) -> anyhow::Result<()> {
    if round == 0 {
        return Ok(());
    }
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
