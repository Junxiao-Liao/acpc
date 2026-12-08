use uuid::Uuid;

use crate::orchestration::answer::collect_answer;
use crate::orchestration::batch::{ActionOutcome, ActionPlan};
use crate::orchestration::child::ChildSession;
use crate::orchestration::driver::{OrchestrationConfig, run_middle_inner};
use crate::orchestration::messages::{WORKER_ROLE, bounded_report, task_payload};
use crate::orchestration::projection::{
    OrchestrationUpdate, agent_text, scoped, session_message, subagent,
};

#[derive(Clone, Copy)]
pub enum ChildLayer<'a> {
    Middle(&'a str),
    Worker,
}

pub async fn execute_action(
    plan: ActionPlan,
    config: OrchestrationConfig<'_>,
    parent_scope: &str,
    layer: ChildLayer<'_>,
) -> ActionOutcome {
    match plan {
        ActionPlan::Cancel { worker, child } => cancel_action(worker, child, parent_scope).await,
        ActionPlan::Spawn { worker, task } => {
            let projection_id = Uuid::new_v4().to_string();
            let harness = match layer {
                ChildLayer::Middle(middle) => middle,
                ChildLayer::Worker => config.worker,
            };
            let wire_cwd = configured_wire_cwd(config, harness);
            let mut events = Vec::new();
            events.push(scoped(
                parent_scope,
                subagent(&projection_id, &worker, &wire_cwd, "running", None),
            ));
            events.push(scoped(
                parent_scope,
                session_message(parent_scope, &projection_id, &task),
            ));
            match ChildSession::open(
                config.registry,
                config.local_cwd,
                harness,
                projection_id.clone(),
            )
            .await
            {
                Ok(child) => {
                    complete_assignment(child, worker, task, config, parent_scope, events, layer)
                        .await
                }
                Err(_) => {
                    failed_without_child(worker, projection_id, wire_cwd, parent_scope, events)
                }
            }
        }
        ActionPlan::Send {
            worker,
            task,
            child,
        } => {
            let mut events = Vec::new();
            events.push(scoped(
                parent_scope,
                subagent(
                    &child.projection_id,
                    &worker,
                    &child.wire_cwd,
                    "running",
                    None,
                ),
            ));
            events.push(scoped(
                parent_scope,
                session_message(parent_scope, &child.projection_id, &task),
            ));
            complete_assignment(child, worker, task, config, parent_scope, events, layer).await
        }
    }
}

async fn complete_assignment(
    mut child: ChildSession,
    worker: String,
    task: String,
    config: OrchestrationConfig<'_>,
    parent_scope: &str,
    mut events: Vec<OrchestrationUpdate>,
    layer: ChildLayer<'_>,
) -> ActionOutcome {
    let result = match layer {
        ChildLayer::Middle(_) => {
            Box::pin(run_middle_inner(&mut child, config, &task, &mut events)).await
        }
        ChildLayer::Worker => run_worker_inner(&mut child, &task).await,
    };
    finish_assignment(child, worker, result, parent_scope, events).await
}

pub async fn run_worker_inner(child: &mut ChildSession, task: &str) -> anyhow::Result<String> {
    let prompt = task_payload(WORKER_ROLE, task)?;
    let native = child
        .native
        .as_mut()
        .ok_or_else(|| anyhow::anyhow!("orchestrated child is closed"))?;
    collect_answer(native, &prompt).await
}

async fn finish_assignment(
    child: ChildSession,
    worker: String,
    result: anyhow::Result<String>,
    parent_scope: &str,
    mut events: Vec<OrchestrationUpdate>,
) -> ActionOutcome {
    match result {
        Ok(answer) => {
            events.push(scoped(&child.projection_id, agent_text(&answer)));
            let text = bounded_report(&answer);
            events.push(scoped(
                parent_scope,
                session_message(&child.projection_id, parent_scope, &text),
            ));
            events.push(scoped(
                parent_scope,
                subagent(&child.projection_id, &worker, &child.wire_cwd, "idle", None),
            ));
            ActionOutcome {
                worker,
                status: "completed",
                text,
                child: Some(child),
                events,
            }
        }
        Err(_) => {
            let projection_id = child.projection_id.clone();
            let wire_cwd = child.wire_cwd.clone();
            child.shutdown().await;
            events.push(scoped(
                parent_scope,
                session_message(&projection_id, parent_scope, "worker failed"),
            ));
            events.push(scoped(
                parent_scope,
                subagent(&projection_id, &worker, &wire_cwd, "idle", Some("error")),
            ));
            ActionOutcome {
                worker,
                status: "failed",
                text: "worker failed".to_owned(),
                child: None,
                events,
            }
        }
    }
}

async fn cancel_action(worker: String, child: ChildSession, parent_scope: &str) -> ActionOutcome {
    let projection_id = child.projection_id.clone();
    let wire_cwd = child.wire_cwd.clone();
    child.shutdown().await;
    let events = vec![
        scoped(
            parent_scope,
            session_message(&projection_id, parent_scope, "worker cancelled"),
        ),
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
    ];
    ActionOutcome {
        worker,
        status: "cancelled",
        text: "worker cancelled".to_owned(),
        child: None,
        events,
    }
}

fn failed_without_child(
    worker: String,
    projection_id: String,
    wire_cwd: String,
    parent_scope: &str,
    mut events: Vec<OrchestrationUpdate>,
) -> ActionOutcome {
    events.push(scoped(
        parent_scope,
        session_message(&projection_id, parent_scope, "worker failed"),
    ));
    events.push(scoped(
        parent_scope,
        subagent(&projection_id, &worker, &wire_cwd, "idle", Some("error")),
    ));
    ActionOutcome {
        worker,
        status: "failed",
        text: "worker failed".to_owned(),
        child: None,
        events,
    }
}

fn configured_wire_cwd(config: OrchestrationConfig<'_>, harness_id: &str) -> String {
    config
        .registry
        .harness(harness_id)
        .and_then(|harness| harness.wire_cwd(config.local_cwd))
        .unwrap_or("")
        .to_owned()
}
