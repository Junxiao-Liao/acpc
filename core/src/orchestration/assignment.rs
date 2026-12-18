use crate::orchestration::answer::{collect_answer, redact_text};
use crate::orchestration::child::ChildSession;
use crate::orchestration::control::ActiveContext;
use crate::orchestration::fallback::{
    FallbackDirective, error_prompt, parse_fallback, results_prompt,
};
use crate::orchestration::messages::bounded_report;
use crate::orchestration::worker_names::{child_meta, stop_reason};

const MAX_CHILD_FALLBACK_ROUNDS: usize = 8;
use crate::orchestration::policy::OrchestrationTier;
use crate::orchestration::projection::{
    ProjectionMeta, ProjectionSender, publish, scoped_with_meta, session_message, subagent,
};

pub(super) async fn spawn_and_run(
    active: &ActiveContext,
    worker: String,
    spawn_seq: u64,
    projection_id: String,
    task: String,
    assignment_token: tokio_util::sync::CancellationToken,
) -> Result<(String, ChildSession), String> {
    let (harness, model, tier) = downstream_assignment(active);
    let wire_cwd = active
        .config
        .registry
        .harness(harness)
        .and_then(|harness| harness.wire_cwd(&active.config.local_cwd))
        .unwrap_or("")
        .to_owned();
    let meta = ProjectionMeta::child(&active.scope, tier, &worker, spawn_seq)
        .with_execution(harness, model, None);
    publish(
        &active.sender,
        scoped_with_meta(
            &active.scope,
            &meta,
            subagent(&projection_id, &worker, &wire_cwd, "running", None),
        ),
    )
    .await
    .map_err(|error| error.to_string())?;
    publish(
        &active.sender,
        scoped_with_meta(
            &projection_id,
            &meta,
            session_message(&active.scope, &projection_id, &task),
        ),
    )
    .await
    .map_err(|error| error.to_string())?;
    let opening = ChildSession::open(
        &active.config,
        harness,
        model,
        projection_id.clone(),
        tier,
        worker.clone(),
        spawn_seq,
        active.scope.clone(),
    );
    tokio::pin!(opening);
    let opened = tokio::select! {
        biased;
        _ = assignment_token.cancelled() => Err(anyhow::anyhow!("worker '{worker}' cancelled")),
        opened = &mut opening => opened,
    };
    let mut child = match opened {
        Ok(child) => child,
        Err(error) => {
            let message = if assignment_token.is_cancelled() {
                format!("worker '{worker}' cancelled")
            } else {
                format!("worker '{worker}' failed to start: {error:#}")
            };
            let message = bounded_report(&message);
            publish_terminal(
                &active.sender,
                &active.scope,
                &meta,
                &projection_id,
                &worker,
                &wire_cwd,
                if assignment_token.is_cancelled() {
                    "cancelled"
                } else {
                    stop_reason(&active.sender)
                },
                &message,
            )
            .await?;
            return Err(message);
        }
    };
    let result = run_child_prompt(&mut child, active, &task, assignment_token.clone()).await;
    let outcome =
        finish_assignment(child, worker.clone(), result, active, &assignment_token).await?;
    match outcome.0 {
        Ok(report) => outcome
            .1
            .map(|child| (report, child))
            .ok_or_else(|| "worker completion state was inconsistent".to_owned()),
        Err(error) => Err(error),
    }
}

pub(super) fn downstream_assignment(
    active: &ActiveContext,
) -> (&str, Option<&str>, OrchestrationTier) {
    if active.tier == OrchestrationTier::Lead
        && let Some(middle) = active.config.active.middle.as_deref()
    {
        return (
            middle,
            active.config.active.middle_model.as_deref(),
            OrchestrationTier::Middle,
        );
    }
    (
        active.config.active.worker.as_str(),
        active.config.active.worker_model.as_deref(),
        OrchestrationTier::Worker,
    )
}

pub(super) async fn run_child_prompt(
    child: &mut ChildSession,
    active: &ActiveContext,
    task: &str,
    cancellation: tokio_util::sync::CancellationToken,
) -> anyhow::Result<String> {
    let mut assignment_sender = active.sender.clone();
    assignment_sender.cancellation = cancellation;
    child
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
        for round in 0..=MAX_CHILD_FALLBACK_ROUNDS {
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
            )
            .await?;
            if child.tier == OrchestrationTier::Worker || !child.fallback_enabled {
                return Ok(answer);
            }
            match parse_fallback(&answer) {
                FallbackDirective::None => return Ok(answer),
                FallbackDirective::Error(error) => {
                    anyhow::ensure!(
                        round < MAX_CHILD_FALLBACK_ROUNDS,
                        "orchestration fallback round limit"
                    );
                    prompt = error_prompt(&error);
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
                }
            }
        }
        Err(anyhow::anyhow!("orchestration fallback round limit"))
    }
    .await;
    child.control.deactivate().await;
    result
}

pub(super) async fn finish_assignment(
    child: ChildSession,
    worker: String,
    result: anyhow::Result<String>,
    active: &ActiveContext,
    assignment_token: &tokio_util::sync::CancellationToken,
) -> Result<(Result<String, String>, Option<ChildSession>), String> {
    let meta = child_meta(&child);
    let projection_id = child.projection_id.clone();
    let wire_cwd = child.wire_cwd.clone();
    let secrets = vec![
        child.control.token().to_owned(),
        child.control.endpoint().location.clone(),
    ];
    if assignment_token.is_cancelled() {
        child.shutdown().await;
        let detail = bounded_report(&redact_text(
            &format!("worker '{worker}' cancelled"),
            &secrets,
        ));
        publish_terminal(
            &active.sender,
            &active.scope,
            &meta,
            &projection_id,
            &worker,
            &wire_cwd,
            "cancelled",
            &detail,
        )
        .await?;
        return Ok((Err(detail), None));
    }
    match result {
        Ok(answer) => {
            let report = bounded_report(&answer);
            let publication = async {
                publish(
                    &active.sender,
                    scoped_with_meta(
                        &active.scope,
                        &meta,
                        session_message(&projection_id, &active.scope, &report),
                    ),
                )
                .await?;
                publish(
                    &active.sender,
                    scoped_with_meta(
                        &active.scope,
                        &meta,
                        subagent(&projection_id, &worker, &wire_cwd, "idle", None),
                    ),
                )
                .await
            }
            .await;
            if let Err(error) = publication {
                child.shutdown().await;
                return Err(error.to_string());
            }
            Ok((Ok(report), Some(child)))
        }
        Err(error) => {
            let cancelled = assignment_token.is_cancelled();
            let detail = if cancelled {
                format!("worker '{worker}' cancelled")
            } else {
                format!("worker '{worker}' failed: {error:#}")
            };
            let detail = bounded_report(&redact_text(&detail, &secrets));
            child.shutdown().await;
            publish_terminal(
                &active.sender,
                &active.scope,
                &meta,
                &projection_id,
                &worker,
                &wire_cwd,
                if cancelled { "cancelled" } else { "error" },
                &detail,
            )
            .await?;
            Ok((Err(detail), None))
        }
    }
}

pub(super) async fn publish_assignment_start(
    active: &ActiveContext,
    child: &ChildSession,
    task: &str,
) -> Result<(), String> {
    let meta = child_meta(child);
    publish(
        &active.sender,
        scoped_with_meta(
            &active.scope,
            &meta,
            subagent(
                &child.projection_id,
                &child.worker_name,
                &child.wire_cwd,
                "running",
                None,
            ),
        ),
    )
    .await
    .map_err(|error| error.to_string())?;
    publish(
        &active.sender,
        scoped_with_meta(
            &child.projection_id,
            &meta,
            session_message(&active.scope, &child.projection_id, task),
        ),
    )
    .await
    .map_err(|error| error.to_string())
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
) -> Result<(), String> {
    publish(
        sender,
        scoped_with_meta(
            parent_scope,
            meta,
            session_message(projection_id, parent_scope, message),
        ),
    )
    .await
    .map_err(|error| error.to_string())?;
    publish(
        sender,
        scoped_with_meta(
            parent_scope,
            meta,
            subagent(projection_id, worker, wire_cwd, "idle", Some(stop_reason)),
        ),
    )
    .await
    .map_err(|error| error.to_string())
}
