use std::sync::Arc;
use std::time::Instant;

use futures_util::FutureExt;

use acpc_protocol::orchestration::{AssignmentOutcomeStatus, SubagentOutcome};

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

type ObservedExecution = Arc<tokio::sync::Mutex<(Option<String>, Option<String>)>>;

#[allow(clippy::too_many_arguments)]
pub(crate) async fn run_assignment(
    shared: Arc<ControlShared>,
    active: ActiveContext,
    worker: String,
    spawn_seq: u64,
    projection_id: String,
    task: String,
    assignment_token: tokio_util::sync::CancellationToken,
    launch: AssignmentLaunch,
) {
    let started = Instant::now();
    let observed: ObservedExecution = Arc::new(tokio::sync::Mutex::new((None, None)));
    let execution = std::panic::AssertUnwindSafe(execute_assignment(
        Arc::clone(&shared),
        active.clone(),
        worker.clone(),
        spawn_seq,
        projection_id.clone(),
        task,
        assignment_token.clone(),
        launch.clone(),
        Arc::clone(&observed),
    ))
    .catch_unwind()
    .await;
    let elapsed_ms = started.elapsed().as_millis().min(u128::from(u64::MAX)) as u64;
    let cancelled = assignment_token.is_cancelled() || active.sender.cancellation.is_cancelled();
    let (status, report) = match execution {
        Ok(Ok(report)) if !cancelled => (AssignmentOutcomeStatus::Done, bounded_report(&report)),
        Ok(Ok(_)) => (
            AssignmentOutcomeStatus::Cancelled,
            bounded_report(&format!("worker '{worker}' cancelled")),
        ),
        Ok(Err(_error)) if cancelled => (
            AssignmentOutcomeStatus::Cancelled,
            bounded_report(&format!("worker '{worker}' cancelled")),
        ),
        Ok(Err(error)) => (
            AssignmentOutcomeStatus::Failed,
            bounded_report(&format!("worker '{worker}' failed: {error:#}")),
        ),
        Err(_) => (
            AssignmentOutcomeStatus::Failed,
            bounded_report(&format!(
                "worker '{worker}' failed: assignment task panicked"
            )),
        ),
    };
    let report = redact_text(
        &report,
        &[shared.token.clone(), shared.endpoint().location.clone()],
    );
    let harness = launch.harness_id.clone();
    let (observed_model, observed_effort) = observed.lock().await.clone();
    let model = observed_model.or_else(|| launch.model_id.clone());
    let effort = observed_effort.or_else(|| launch.effort.clone());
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
        model.as_deref(),
        effort.as_deref(),
    );
    let terminal_reason = match status {
        AssignmentOutcomeStatus::Done => "completed",
        AssignmentOutcomeStatus::Failed => "error",
        AssignmentOutcomeStatus::Cancelled => "cancelled",
    };
    let _ = publish_terminal(
        &active.sender,
        &active.scope,
        &meta,
        &projection_id,
        &worker,
        &wire_cwd,
        terminal_reason,
        &report,
        Some(elapsed_ms),
    )
    .await;
    shared
        .finish_assignment(
            &projection_id,
            SubagentOutcome {
                handle: projection_id.clone(),
                worker,
                status,
                report,
                elapsed_ms,
            },
        )
        .await;
}

#[allow(clippy::too_many_arguments)]
async fn execute_assignment(
    shared: Arc<ControlShared>,
    active: ActiveContext,
    worker: String,
    spawn_seq: u64,
    projection_id: String,
    task: String,
    assignment_token: tokio_util::sync::CancellationToken,
    launch: AssignmentLaunch,
    observed: ObservedExecution,
) -> anyhow::Result<String> {
    let harness = launch.harness_id.clone();
    let model = launch.model_id.clone();
    let effort = launch.effort.clone();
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
        model.as_deref(),
        effort.as_deref(),
    );
    publish(
        &active.sender,
        scoped_with_meta(
            &active.scope,
            &meta,
            subagent(&projection_id, &worker, &wire_cwd, "running", None, None),
        ),
    )
    .await?;
    publish(
        &active.sender,
        scoped_with_meta(
            &projection_id,
            &meta,
            session_message(&active.scope, &projection_id, &task),
        ),
    )
    .await?;
    let opening = ChildSession::open(
        &active.config,
        &harness,
        model.as_deref(),
        effort.as_deref(),
        projection_id.clone(),
        tier,
        worker.clone(),
        spawn_seq,
        active.scope.clone(),
    );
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
            let detail = if cancelled {
                format!("worker '{worker}' cancelled")
            } else {
                format!("worker '{worker}' failed to start: {error:#}")
            };
            anyhow::bail!(detail);
        }
    };
    if let Some(broker) = active.sender.broker.as_ref() {
        let policy = broker.policy().await;
        if let Some(native) = child.native.as_mut() {
            let _ = native.set_mode(policy.as_str()).await;
        }
    }
    *observed.lock().await = (child.model_id.clone(), child.effort.clone());
    let actual_meta = ProjectionMeta::child(&active.scope, tier, &worker, spawn_seq)
        .with_execution(&harness, child.model_id.as_deref(), child.effort.as_deref());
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
            anyhow::bail!(detail)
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
    let result = async {
        let mut prompt = child.prompt_for_task(task);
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
        for round in 0..=MAX_CHILD_FALLBACK_ROUNDS {
            if round > 0
                && let Some(broker) = assignment_sender.broker.as_ref()
            {
                let current = broker.policy().await;
                if Some(current) != applied_policy {
                    let _ = native.set_mode(current.as_str()).await;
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
                true,
                Some(review_router.clone()),
            )
            .await?;
            if child.tier != OrchestrationTier::Worker && child.fallback_enabled {
                match parse_fallback(&answer) {
                    FallbackDirective::Error(error) => {
                        anyhow::ensure!(
                            round < MAX_CHILD_FALLBACK_ROUNDS,
                            "orchestration fallback round limit"
                        );
                        prompt = error_prompt(&error);
                        continue;
                    }
                    FallbackDirective::Delegate(actions) => {
                        anyhow::ensure!(
                            round < MAX_CHILD_FALLBACK_ROUNDS,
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
                anyhow::ensure!(
                    round < MAX_CHILD_FALLBACK_ROUNDS,
                    "orchestration fallback round limit"
                );
                prompt = join;
                continue;
            }
            return Ok(answer);
        }
        Err(anyhow::anyhow!("orchestration fallback round limit"))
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
    publish(
        sender,
        scoped_with_meta(
            parent_scope,
            meta,
            session_message(projection_id, parent_scope, message),
        ),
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
