use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use futures_util::FutureExt;

use acpc_protocol::orchestration::{AssignmentOutcomeStatus, SubagentFailureClass, SubagentOutcome};

use crate::driver_error::{DriverError, classify_driver_error, enrich_driver_error};
use crate::local_events::subagent_assignments::{
    STATUS_CANCELLED, STATUS_COMPLETED, STATUS_FAILED, STATUS_ORPHANED, SubagentAssignmentRecord,
};
use crate::orchestration::answer::{collect_answer, redact_text};
use crate::orchestration::child::ChildSession;
use crate::orchestration::control::{
    ActiveContext, AssignmentLaunch, ControlShared, ParentLink, ParentReviewRouter,
};
use crate::orchestration::fallback::{
    FallbackDirective, error_prompt, parse_fallback, results_prompt,
};
use crate::orchestration::join::{JoinProgress, continuation_prompt};
use crate::orchestration::messages::bounded_report;
use crate::orchestration::policy::OrchestrationTier;
use crate::orchestration::projection::{
    ProjectionMeta, ProjectionSender, publish, scoped_with_meta, session_message, subagent,
};
use crate::orchestration::worker_names::child_meta;
use crate::tier_preferences::{protocol_tier, resolve_tier_model};

const MAX_CHILD_FALLBACK_ROUNDS: usize = 12;

pub(crate) struct AssignmentSpec {
    pub handle: String,
    pub worker: String,
    pub spawn_seq: u64,
    pub task: String,
    pub resume_record: Option<SubagentAssignmentRecord>,
    pub native_resume: bool,
    pub timeout_secs: u64,
}

pub(crate) fn start_timeout_watch(
    timeout_secs: u64,
    assignment_token: tokio_util::sync::CancellationToken,
    parent_token: tokio_util::sync::CancellationToken,
) -> (Arc<AtomicBool>, tokio::task::JoinHandle<()>) {
    let hit = Arc::new(AtomicBool::new(false));
    let timeout_hit = Arc::clone(&hit);
    let timeout_token = assignment_token.clone();
    let task = tokio::spawn(async move {
        tokio::select! {
            _ = tokio::time::sleep(Duration::from_secs(timeout_secs)) => {
                timeout_hit.store(true, Ordering::SeqCst);
                timeout_token.cancel();
            }
            _ = assignment_token.cancelled() => {}
            _ = parent_token.cancelled() => {}
        }
    });
    (hit, task)
}

pub(crate) struct OpenedAssignment {
    pub child: ChildSession,
    pub model_id: Option<String>,
    pub effort: Option<String>,
    pub native_session_id: Option<String>,
}

pub(crate) struct StartupFailure {
    pub error: anyhow::Error,
    pub cancelled: bool,
}

pub(crate) async fn open_assignment(
    shared: Arc<ControlShared>,
    active: ActiveContext,
    spec: &AssignmentSpec,
    launch: &AssignmentLaunch,
    assignment_token: tokio_util::sync::CancellationToken,
) -> Result<OpenedAssignment, StartupFailure> {
    let worker = spec.worker.clone();
    let spawn_seq = spec.spawn_seq;
    let projection_id = spec.handle.clone();
    let harness = launch.harness_id.clone();
    let tier = launch.tier;
    let wire_cwd = active
        .config
        .registry
        .harness(&harness)
        .and_then(|harness| harness.wire_cwd(&active.config.local_cwd))
        .unwrap_or("")
        .to_owned();
    let meta = ProjectionMeta::child(&active.scope, tier, &worker, spawn_seq).with_execution(
        &harness,
        launch.model_id.as_deref(),
        launch.effort.as_deref(),
    );
    let _ = publish(
        &active.sender,
        scoped_with_meta(
            &active.scope,
            &meta,
            subagent(&projection_id, &worker, &wire_cwd, "running", None, None),
        ),
    )
    .await;
    let _ = publish(
        &active.sender,
        scoped_with_meta(
            &projection_id,
            &meta,
            session_message(&active.scope, &projection_id, &spec.task),
        ),
    )
    .await;
    let mut native_resume_session_id = native_resume_target(spec, launch);
    let mut recovery_context = if native_resume_session_id.is_none() {
        compile_spec_recovery_context(&active, spec).await
    } else {
        None
    };
    let opening = async {
        loop {
            let opened = ChildSession::open(
                &active.config,
                &harness,
                launch.model_id.as_deref(),
                launch.effort.as_deref(),
                projection_id.clone(),
                tier,
                worker.clone(),
                spawn_seq,
                active.scope.clone(),
                native_resume_session_id.as_deref(),
                recovery_context.as_deref(),
            )
            .await;
            match opened {
                Err(error) if native_resume_session_id.is_some() => {
                    crate::diagnostics::log(
                        crate::diagnostics::LogLevel::Info,
                        "orchestration",
                        "worker_native_resume_fallback",
                        format!("worker '{worker}' native resume unavailable; using semantic handoff"),
                        crate::diagnostics::LogFields::new()
                            .worker(worker.clone())
                            .harness(harness.clone())
                            .details(serde_json::json!({
                                "error": format!("{error:#}"),
                            })),
                    );
                    native_resume_session_id = None;
                    recovery_context = compile_spec_recovery_context(&active, spec).await;
                }
                opened => return opened,
            }
        }
    };
    tokio::pin!(opening);
    let mut cancelled_while_opening = false;
    let opened = tokio::select! {
        biased;
        _ = assignment_token.cancelled() => {
            cancelled_while_opening = true;
            None
        }
        opened = &mut opening => Some(opened),
    };
    let opened = match opened {
        Some(opened) => opened,
        None => opening.await,
    };
    let mut child = match opened {
        Ok(child) => child,
        Err(error) => {
            let cancelled = cancelled_while_opening || assignment_token.is_cancelled();
            return Err(StartupFailure { error, cancelled });
        }
    };
    let native_session_id = child.native_session_id().map(str::to_owned);
    if let Some(native_session_id) = native_session_id.as_deref()
        && let Err(error) = active
            .config
            .store
            .bind_subagent_native_session(&projection_id, native_session_id)
            .await
    {
        crate::diagnostics::log_error(
            "orchestration",
            "worker_native_session_persist_failed",
            format!("worker '{worker}' native session binding could not be persisted"),
            crate::diagnostics::LogFields::new()
                .worker(worker.clone())
                .harness(harness.clone())
                .details(serde_json::json!({
                    "error": format!("{error:#}"),
                })),
        );
    }
    crate::diagnostics::log(
        crate::diagnostics::LogLevel::Info,
        "orchestration",
        "worker_spawned",
        format!("worker '{worker}' session opened"),
        crate::diagnostics::LogFields::new()
            .worker(worker.clone())
            .harness(harness.clone())
            .details(serde_json::json!({
                "spawn_seq": spawn_seq,
                "tier": format!("{tier:?}"),
                "model": child.model_id,
                "effort": child.effort,
                "native_session_id": native_session_id,
                "resumed": spec.resume_record.is_some(),
                "native_resumed": native_resume_session_id.is_some(),
            })),
    );
    if let Some(broker) = active.sender.broker.as_ref() {
        let policy = broker.policy().await;
        let mode_result = match child.native.as_mut() {
            Some(native) => native.set_mode(policy.as_str()).await.map(|_| ()),
            None => Ok(()),
        };
        if let Err(error) = mode_result {
            child.shutdown().await;
            return Err(StartupFailure {
                error,
                cancelled: cancelled_while_opening || assignment_token.is_cancelled(),
            });
        }
    }
    let actual_meta = ProjectionMeta::child(&active.scope, tier, &worker, spawn_seq)
        .with_execution(&harness, child.model_id.as_deref(), child.effort.as_deref())
        .with_native_session(native_session_id.as_deref());
    let _ = publish(
        &active.sender,
        scoped_with_meta(
            &projection_id,
            &actual_meta,
            serde_json::json!({
                "sessionUpdate":"current_model_update",
                "currentModelId":child.model_id,
            }),
        ),
    )
    .await;
    child.control.shared().set_parent(ParentLink {
        control: Arc::clone(&shared),
        assignment_handle: projection_id.clone(),
    });
    shared
        .set_assignment_state(
            &projection_id,
            acpc_protocol::orchestration::AssignmentLifecycle::Running,
        )
        .await;
    Ok(OpenedAssignment {
        model_id: child.model_id.clone(),
        effort: child.effort.clone(),
        native_session_id,
        child,
    })
}

fn native_resume_target(spec: &AssignmentSpec, launch: &AssignmentLaunch) -> Option<String> {
    if !spec.native_resume {
        return None;
    }
    let record = spec.resume_record.as_ref()?;
    if record.harness_id != launch.harness_id {
        return None;
    }
    let failure_class = record
        .failure_class
        .as_deref()
        .and_then(SubagentFailureClass::parse);
    if matches!(
        failure_class,
        Some(SubagentFailureClass::Oom | SubagentFailureClass::FatalError)
    ) || (record.status != STATUS_ORPHANED
        && failure_class == Some(SubagentFailureClass::TransientCrash))
    {
        return None;
    }
    record.native_session_id.clone()
}

async fn compile_spec_recovery_context(
    active: &ActiveContext,
    spec: &AssignmentSpec,
) -> Option<String> {
    let record = spec.resume_record.as_ref()?;
    crate::orchestration::recovery::compile_recovery_context(
        &active.config.store,
        &active.config.logical_session_id,
        record,
        &active.config.local_cwd,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn finalize_assignment(
    shared: &Arc<ControlShared>,
    active: &ActiveContext,
    worker: &str,
    spawn_seq: u64,
    projection_id: &str,
    launch: &AssignmentLaunch,
    model_id: Option<&str>,
    effort: Option<&str>,
    native_session_id: Option<&str>,
    elapsed_ms: u64,
    status: AssignmentOutcomeStatus,
    failure_class: Option<SubagentFailureClass>,
    report: String,
) {
    let progress_snapshot = if status == AssignmentOutcomeStatus::Done {
        None
    } else {
        crate::orchestration::recovery::compile_progress_snapshot(
            &active.config.store,
            &active.config.logical_session_id,
            projection_id,
        )
        .await
    };
    let report = match progress_snapshot {
        Some(snapshot) => match crate::orchestration::policy::interrupted_report(&report, &snapshot)
        {
            Ok(rendered) => rendered,
            Err(_) => report,
        },
        None => report,
    };
    let report = bounded_report(&report);
    let report = redact_text(
        &report,
        &[shared.token.clone(), shared.endpoint().location.clone()],
    );
    if status == AssignmentOutcomeStatus::Failed {
        crate::diagnostics::log_error(
            "orchestration",
            "worker_failed",
            format!("worker '{worker}' failed"),
            crate::diagnostics::LogFields::new()
                .worker(worker.to_owned())
                .details(serde_json::json!({
                    "report": report,
                    "elapsed_ms": elapsed_ms,
                })),
        );
    } else {
        crate::diagnostics::log(
            crate::diagnostics::LogLevel::Info,
            "orchestration",
            "worker_finished",
            format!("worker '{worker}' finished with status {status:?}"),
            crate::diagnostics::LogFields::new()
                .worker(worker.to_owned())
                .details(serde_json::json!({
                    "status": format!("{status:?}"),
                    "elapsed_ms": elapsed_ms,
                })),
        );
    }
    let harness = launch.harness_id.clone();
    let model = model_id
        .map(str::to_owned)
        .or_else(|| launch.model_id.clone());
    let effort = effort.map(str::to_owned).or_else(|| launch.effort.clone());
    let tier = launch.tier;
    let wire_cwd = active
        .config
        .registry
        .harness(&harness)
        .and_then(|harness| harness.wire_cwd(&active.config.local_cwd))
        .unwrap_or("")
        .to_owned();
    let meta = ProjectionMeta::child(&active.scope, tier, worker, spawn_seq)
        .with_execution(&harness, model.as_deref(), effort.as_deref())
        .with_native_session(native_session_id);
    let terminal_reason = match status {
        AssignmentOutcomeStatus::Done => "completed",
        AssignmentOutcomeStatus::Failed => "error",
        AssignmentOutcomeStatus::Cancelled => "cancelled",
    };
    let ledger_status = match status {
        AssignmentOutcomeStatus::Done => STATUS_COMPLETED,
        AssignmentOutcomeStatus::Failed => STATUS_FAILED,
        AssignmentOutcomeStatus::Cancelled => STATUS_CANCELLED,
    };
    let ledger_persisted = match active
        .config
        .store
        .finish_subagent_assignment(
            projection_id,
            ledger_status,
            failure_class.map(SubagentFailureClass::as_str),
            Some(&report),
        )
        .await
    {
        Ok(persisted) => persisted,
        Err(error) => {
            crate::diagnostics::log_error(
                "orchestration",
                "worker_terminal_persist_failed",
                format!("worker '{worker}' terminal state could not be persisted"),
                crate::diagnostics::LogFields::new()
                    .worker(worker.to_owned())
                    .details(serde_json::json!({
                        "error": format!("{error:#}"),
                    })),
            );
            false
        }
    };
    let _ = publish_terminal(
        &active.sender,
        &active.scope,
        &meta,
        projection_id,
        worker,
        &wire_cwd,
        terminal_reason,
        &report,
        Some(elapsed_ms),
    )
    .await;
    let resumable = ledger_persisted
        && matches!(
            status,
            AssignmentOutcomeStatus::Failed | AssignmentOutcomeStatus::Cancelled
        );
    let resume_instruction = resumable
        .then(|| crate::orchestration::policy::resume_instruction(projection_id))
        .and_then(Result::ok);
    shared
        .finish_assignment(
            projection_id,
            SubagentOutcome {
                handle: projection_id.to_owned(),
                label: worker.to_owned(),
                status,
                report,
                elapsed_ms,
                failure_class,
                resumable,
                resume_instruction,
            },
        )
        .await;
}

pub(crate) async fn run_assignment(
    shared: Arc<ControlShared>,
    active: ActiveContext,
    spec: AssignmentSpec,
    assignment_token: tokio_util::sync::CancellationToken,
    launch: AssignmentLaunch,
    opened: OpenedAssignment,
    started: Instant,
    timeout_hit: Arc<AtomicBool>,
) {
    let worker = spec.worker.clone();
    let spawn_seq = spec.spawn_seq;
    let projection_id = spec.handle.clone();
    let model_id = opened.model_id.clone();
    let effort = opened.effort.clone();
    let native_session_id = opened.native_session_id.clone();
    let execution = std::panic::AssertUnwindSafe(execute_assignment(
        Arc::clone(&shared),
        active.clone(),
        worker.clone(),
        projection_id.clone(),
        spec.task.clone(),
        assignment_token.clone(),
        opened,
    ))
    .catch_unwind()
    .await;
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
    finalize_assignment(
        &shared,
        &active,
        &worker,
        spawn_seq,
        &projection_id,
        &launch,
        model_id.as_deref(),
        effort.as_deref(),
        native_session_id.as_deref(),
        elapsed_ms,
        status,
        failure_class,
        report,
    )
    .await;
}

pub(crate) fn classify_subagent_error(error: &anyhow::Error) -> SubagentFailureClass {
    if error.chain().any(|cause| {
        cause
            .downcast_ref::<std::io::Error>()
            .is_some_and(|io| {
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

async fn execute_assignment(
    shared: Arc<ControlShared>,
    active: ActiveContext,
    worker: String,
    projection_id: String,
    task: String,
    assignment_token: tokio_util::sync::CancellationToken,
    opened: OpenedAssignment,
) -> anyhow::Result<String> {
    let mut child = opened.child;
    let result = run_child_prompt(
        &mut child,
        &active,
        &task,
        assignment_token.clone(),
        Arc::clone(&shared),
        &projection_id,
    )
    .await;
    let secrets = vec![
        child.control.token().to_owned(),
        child.control.endpoint().location.clone(),
    ];
    child.control.deactivate().await;
    child.shutdown().await;
    match result {
        Ok(answer) if !assignment_token.is_cancelled() => Ok(answer),
        Ok(_) => anyhow::bail!("worker '{worker}' cancelled"),
        Err(error) => {
            let detail = redact_text(&format!("{error:#}"), &secrets);
            match enrich_driver_error(&error, detail.clone()) {
                Some(enriched) => Err(enriched),
                None => anyhow::bail!(detail),
            }
        }
    }
}

pub(crate) async fn resolve_downstream_assignment(active: &ActiveContext) -> AssignmentLaunch {
    let (harness, configured_model, explicit, tier) = if active.tier == OrchestrationTier::Lead
        && let Some(middle) = active.config.active.middle.as_deref()
    {
        (
            middle.to_owned(),
            active.config.active.middle_model.clone(),
            active.config.active.middle_model_override,
            OrchestrationTier::Middle,
        )
    } else {
        (
            active.config.active.worker.clone(),
            active.config.active.worker_model.clone(),
            active.config.active.worker_model_override,
            OrchestrationTier::Worker,
        )
    };
    if let Ok(registered) = active.config.registry.harness(&harness) {
        let explicit_model = if explicit {
            configured_model.as_deref()
        } else {
            None
        };
        let resolved = resolve_tier_model(
            &active.config.store,
            registered,
            &harness,
            protocol_tier(tier),
            explicit_model,
            configured_model.as_deref(),
        )
        .await;
        return AssignmentLaunch {
            harness_id: harness,
            model_id: resolved.model_id,
            effort: resolved.effort,
            tier,
        };
    }
    AssignmentLaunch {
        harness_id: harness,
        model_id: configured_model,
        effort: None,
        tier,
    }
}

pub(super) async fn run_child_prompt(
    child: &mut ChildSession,
    active: &ActiveContext,
    task: &str,
    cancellation: tokio_util::sync::CancellationToken,
    parent_control: Arc<ControlShared>,
    assignment_handle: &str,
) -> anyhow::Result<String> {
    let mut assignment_sender = active.sender.clone();
    assignment_sender.cancellation = cancellation.clone();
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
        &child.projection_id,
        generation,
        &assignment_sender,
    )
    .await;
    let result = async {
        let mut prompt = child.prompt_for_task(task)?;
        let meta = child_meta(child);
        let native = child
            .native
            .as_mut()
            .ok_or_else(|| anyhow::anyhow!("orchestrated child is closed"))?;
        let review_router = std::sync::Arc::new(ParentReviewRouter {
            shared: parent_control,
            assignment_handle: assignment_handle.to_owned(),
            parent_scope: active.scope.clone(),
            generation: active.generation,
            worker: child.worker_name.clone(),
        });
        let mut join_progress = JoinProgress::default();
        let mut applied_policy = match assignment_sender.broker.as_ref() {
            Some(broker) => Some(broker.policy().await),
            None => None,
        };
        let mut round = 0usize;
        loop {
            if round > 0
                && let Some(broker) = assignment_sender.broker.as_ref()
            {
                let current = broker.policy().await;
                if Some(current) != applied_policy {
                    native.set_mode(current.as_str()).await?;
                    applied_policy = Some(current);
                }
            }
            let secrets = vec![
                child.control.token().to_owned(),
                child.control.endpoint().location.clone(),
            ];
            let answer = collect_answer(
                native,
                &prompt,
                &child.projection_id,
                &assignment_sender,
                &meta,
                secrets.clone(),
                child.fallback_enabled,
                child.tier == OrchestrationTier::Worker,
                Some(review_router.clone()),
                None,
            )
            .await?;
            if child.tier != OrchestrationTier::Worker && child.fallback_enabled {
                match parse_fallback(&answer) {
                    FallbackDirective::Error(error) => {
                        round += 1;
                        anyhow::ensure!(
                            round <= MAX_CHILD_FALLBACK_ROUNDS,
                            "orchestration fallback round limit"
                        );
                        prompt = error_prompt(&error)?;
                        continue;
                    }
                    FallbackDirective::Delegate(actions) => {
                        round += 1;
                        anyhow::ensure!(
                            round <= MAX_CHILD_FALLBACK_ROUNDS,
                            "orchestration fallback round limit"
                        );
                        let results = crate::orchestration::operations::invoke_batch(
                            child.control.shared(),
                            actions,
                        )
                        .await;
                        prompt = results_prompt(&results)?;
                        continue;
                    }
                    FallbackDirective::None => {}
                }
            }
            if let Some(join) = continuation_prompt(
                &child.control,
                &child.projection_id,
                generation,
                &mut join_progress,
                &cancellation,
            )
            .await?
            {
                prompt = join;
                continue;
            }
            anyhow::ensure!(!answer.trim().is_empty(), "orchestration answer was empty");
            return Ok(answer);
        }
    }
    .await;
    child.control.deactivate().await;
    result
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn publish_terminal(
    sender: &ProjectionSender,
    parent_scope: &str,
    meta: &ProjectionMeta,
    projection_id: &str,
    worker: &str,
    wire_cwd: &str,
    stop_reason: &str,
    message: &str,
    elapsed_ms: Option<u64>,
) -> anyhow::Result<()> {
    let mut terminal_message = session_message(projection_id, parent_scope, message);
    terminal_message["terminalStopReason"] = serde_json::json!(stop_reason);
    publish(
        sender,
        scoped_with_meta(parent_scope, meta, terminal_message),
    )
    .await?;
    publish(
        sender,
        scoped_with_meta(
            parent_scope,
            meta,
            subagent(
                projection_id,
                worker,
                wire_cwd,
                "idle",
                Some(stop_reason),
                elapsed_ms,
            ),
        ),
    )
    .await
}
