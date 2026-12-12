use uuid::Uuid;

use crate::orchestration::answer::collect_answer;
use crate::orchestration::batch::{ActionOutcome, ActionPlan};
use crate::orchestration::child::ChildSession;
use crate::orchestration::driver::{OrchestrationConfig, run_middle_inner};
use crate::orchestration::messages::{WORKER_ROLE, bounded_report, task_payload};
use crate::orchestration::projection::{
    ProjectionSender, agent_text, publish, scoped, session_message, subagent,
};

pub(super) async fn execute_worker_action(
    plan: ActionPlan,
    config: OrchestrationConfig<'_>,
    parent_scope: &str,
    sender: &ProjectionSender,
) -> anyhow::Result<ActionOutcome> {
    match plan {
        ActionPlan::Cancel { worker, child } => {
            cancel_action(worker, child, parent_scope, sender).await
        }
        ActionPlan::Spawn { worker, task } => {
            let projection_id = Uuid::new_v4().to_string();
            let harness = config.worker;
            let model_id = config.worker_model;
            let wire_cwd = configured_wire_cwd(config, harness);
            publish(
                sender,
                scoped(
                    parent_scope,
                    subagent(&projection_id, &worker, &wire_cwd, "running", None),
                ),
            )
            .await?;
            publish(
                sender,
                scoped(
                    parent_scope,
                    session_message(parent_scope, &projection_id, &task),
                ),
            )
            .await?;
            match ChildSession::open(
                config.registry,
                config.local_cwd,
                harness,
                model_id,
                projection_id.clone(),
            )
            .await
            {
                Ok(mut child) => {
                    let result = run_worker_inner(&mut child, &task, sender).await;
                    finish_assignment(child, worker, result, parent_scope, sender).await
                }
                Err(_) => {
                    failed_without_child(worker, projection_id, wire_cwd, parent_scope, sender)
                        .await
                }
            }
        }
        ActionPlan::Send {
            worker,
            task,
            mut child,
        } => {
            publish(
                sender,
                scoped(
                    parent_scope,
                    subagent(
                        &child.projection_id,
                        &worker,
                        &child.wire_cwd,
                        "running",
                        None,
                    ),
                ),
            )
            .await?;
            publish(
                sender,
                scoped(
                    parent_scope,
                    session_message(parent_scope, &child.projection_id, &task),
                ),
            )
            .await?;
            let result = run_worker_inner(&mut child, &task, sender).await;
            finish_assignment(child, worker, result, parent_scope, sender).await
        }
    }
}

pub(super) async fn execute_middle_action(
    plan: ActionPlan,
    config: OrchestrationConfig<'_>,
    parent_scope: &str,
    middle_harness: &str,
    sender: &ProjectionSender,
) -> anyhow::Result<ActionOutcome> {
    match plan {
        ActionPlan::Cancel { worker, child } => {
            cancel_action(worker, child, parent_scope, sender).await
        }
        ActionPlan::Spawn { worker, task } => {
            let projection_id = Uuid::new_v4().to_string();
            let wire_cwd = configured_wire_cwd(config, middle_harness);
            publish(
                sender,
                scoped(
                    parent_scope,
                    subagent(&projection_id, &worker, &wire_cwd, "running", None),
                ),
            )
            .await?;
            publish(
                sender,
                scoped(
                    parent_scope,
                    session_message(parent_scope, &projection_id, &task),
                ),
            )
            .await?;
            match ChildSession::open(
                config.registry,
                config.local_cwd,
                middle_harness,
                config.middle_model,
                projection_id.clone(),
            )
            .await
            {
                Ok(mut child) => {
                    let result = run_middle_inner(&mut child, config, &task, sender).await;
                    finish_assignment(child, worker, result, parent_scope, sender).await
                }
                Err(_) => {
                    failed_without_child(worker, projection_id, wire_cwd, parent_scope, sender)
                        .await
                }
            }
        }
        ActionPlan::Send {
            worker,
            task,
            mut child,
        } => {
            publish(
                sender,
                scoped(
                    parent_scope,
                    subagent(
                        &child.projection_id,
                        &worker,
                        &child.wire_cwd,
                        "running",
                        None,
                    ),
                ),
            )
            .await?;
            publish(
                sender,
                scoped(
                    parent_scope,
                    session_message(parent_scope, &child.projection_id, &task),
                ),
            )
            .await?;
            let result = run_middle_inner(&mut child, config, &task, sender).await;
            finish_assignment(child, worker, result, parent_scope, sender).await
        }
    }
}

async fn run_worker_inner(
    child: &mut ChildSession,
    task: &str,
    sender: &ProjectionSender,
) -> anyhow::Result<String> {
    let prompt = task_payload(WORKER_ROLE, task)?;
    let native = child
        .native
        .as_mut()
        .ok_or_else(|| anyhow::anyhow!("orchestrated child is closed"))?;
    collect_answer(native, &prompt, &child.projection_id, sender).await
}

async fn finish_assignment(
    child: ChildSession,
    worker: String,
    result: anyhow::Result<String>,
    parent_scope: &str,
    sender: &ProjectionSender,
) -> anyhow::Result<ActionOutcome> {
    match result {
        Ok(answer) => {
            publish(sender, scoped(&child.projection_id, agent_text(&answer))).await?;
            let text = bounded_report(&answer);
            publish(
                sender,
                scoped(
                    parent_scope,
                    session_message(&child.projection_id, parent_scope, &text),
                ),
            )
            .await?;
            publish(
                sender,
                scoped(
                    parent_scope,
                    subagent(&child.projection_id, &worker, &child.wire_cwd, "idle", None),
                ),
            )
            .await?;
            Ok(ActionOutcome {
                worker,
                status: "completed",
                text,
                child: Some(child),
            })
        }
        Err(_) => {
            let projection_id = child.projection_id.clone();
            let wire_cwd = child.wire_cwd.clone();
            child.shutdown().await;
            publish(
                sender,
                scoped(
                    parent_scope,
                    session_message(&projection_id, parent_scope, "worker failed"),
                ),
            )
            .await?;
            publish(
                sender,
                scoped(
                    parent_scope,
                    subagent(&projection_id, &worker, &wire_cwd, "idle", Some("error")),
                ),
            )
            .await?;
            Ok(ActionOutcome {
                worker,
                status: "failed",
                text: "worker failed".to_owned(),
                child: None,
            })
        }
    }
}

async fn cancel_action(
    worker: String,
    child: ChildSession,
    parent_scope: &str,
    sender: &ProjectionSender,
) -> anyhow::Result<ActionOutcome> {
    let projection_id = child.projection_id.clone();
    let wire_cwd = child.wire_cwd.clone();
    child.shutdown().await;
    publish(
        sender,
        scoped(
            parent_scope,
            session_message(&projection_id, parent_scope, "worker cancelled"),
        ),
    )
    .await?;
    publish(
        sender,
        scoped(
            parent_scope,
            subagent(
                &projection_id,
                &worker,
                &wire_cwd,
                "idle",
                Some("cancelled"),
            ),
        ),
    )
    .await?;
    Ok(ActionOutcome {
        worker,
        status: "cancelled",
        text: "worker cancelled".to_owned(),
        child: None,
    })
}

async fn failed_without_child(
    worker: String,
    projection_id: String,
    wire_cwd: String,
    parent_scope: &str,
    sender: &ProjectionSender,
) -> anyhow::Result<ActionOutcome> {
    publish(
        sender,
        scoped(
            parent_scope,
            session_message(&projection_id, parent_scope, "worker failed"),
        ),
    )
    .await?;
    publish(
        sender,
        scoped(
            parent_scope,
            subagent(&projection_id, &worker, &wire_cwd, "idle", Some("error")),
        ),
    )
    .await?;
    Ok(ActionOutcome {
        worker,
        status: "failed",
        text: "worker failed".to_owned(),
        child: None,
    })
}

fn configured_wire_cwd(config: OrchestrationConfig<'_>, harness_id: &str) -> String {
    config
        .registry
        .harness(harness_id)
        .and_then(|harness| harness.wire_cwd(config.local_cwd))
        .unwrap_or("")
        .to_owned()
}
