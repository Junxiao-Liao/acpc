use std::collections::BTreeMap;

use acpc_protocol::orchestration::{DispatchAction, DispatchBatch};
use anyhow::{anyhow, ensure};
use futures_util::future::join_all;

use crate::orchestration::assignment::{ChildLayer, execute_action};
use crate::orchestration::child::ChildSession;
use crate::orchestration::driver::OrchestrationConfig;
use crate::orchestration::messages::WorkerReport;
use crate::orchestration::projection::ProjectionSender;

const MAX_CHILDREN: usize = 8;

pub struct ActionOutcome {
    pub worker: String,
    pub status: &'static str,
    pub text: String,
    pub child: Option<ChildSession>,
}

pub enum ActionPlan {
    Spawn {
        worker: String,
        task: String,
    },
    Send {
        worker: String,
        task: String,
        child: ChildSession,
    },
    Cancel {
        worker: String,
        child: ChildSession,
    },
}

pub(super) async fn execute_worker_batch(
    children: &mut BTreeMap<String, ChildSession>,
    batch: DispatchBatch,
    config: OrchestrationConfig<'_>,
    parent_scope: &str,
    sender: &ProjectionSender,
) -> anyhow::Result<Vec<WorkerReport>> {
    execute_batch(
        children,
        batch,
        config,
        parent_scope,
        ChildLayer::Worker,
        sender,
    )
    .await
}

pub(super) async fn execute_middle_batch(
    children: &mut BTreeMap<String, ChildSession>,
    batch: DispatchBatch,
    config: OrchestrationConfig<'_>,
    parent_scope: &str,
    sender: &ProjectionSender,
) -> anyhow::Result<Vec<WorkerReport>> {
    let middle = config
        .middle
        .ok_or_else(|| anyhow!("orchestration middle harness is not configured"))?;
    execute_batch(
        children,
        batch,
        config,
        parent_scope,
        ChildLayer::Middle(middle),
        sender,
    )
    .await
}

async fn execute_batch(
    children: &mut BTreeMap<String, ChildSession>,
    batch: DispatchBatch,
    config: OrchestrationConfig<'_>,
    parent_scope: &str,
    layer: ChildLayer<'_>,
    sender: &ProjectionSender,
) -> anyhow::Result<Vec<WorkerReport>> {
    validate_state(children, &batch)?;
    let plans = plan_actions(children, batch)?;
    let outcomes = join_all(
        plans
            .into_iter()
            .map(|plan| execute_action(plan, config, parent_scope, layer, sender)),
    )
    .await;
    finish_batch(children, outcomes)
}

fn validate_state(
    children: &BTreeMap<String, ChildSession>,
    batch: &DispatchBatch,
) -> anyhow::Result<()> {
    let spawns = batch
        .actions
        .iter()
        .filter(|action| matches!(action, DispatchAction::Spawn { .. }))
        .count();
    ensure!(
        children.len() + spawns <= MAX_CHILDREN,
        "invalid orchestration directives"
    );
    for action in &batch.actions {
        match action {
            DispatchAction::Spawn { worker, .. } => ensure!(
                !children.contains_key(worker),
                "invalid orchestration directives"
            ),
            DispatchAction::Send { worker, .. } | DispatchAction::Cancel { worker } => ensure!(
                children.contains_key(worker),
                "invalid orchestration directives"
            ),
        }
    }
    Ok(())
}

fn plan_actions(
    children: &mut BTreeMap<String, ChildSession>,
    batch: DispatchBatch,
) -> anyhow::Result<Vec<ActionPlan>> {
    let mut plans = Vec::new();
    for action in batch.actions {
        match action {
            DispatchAction::Spawn { worker, task } => {
                plans.push(ActionPlan::Spawn { worker, task })
            }
            DispatchAction::Send { worker, task } => {
                let child = children
                    .remove(&worker)
                    .ok_or_else(|| anyhow!("invalid orchestration directives"))?;
                plans.push(ActionPlan::Send {
                    worker,
                    task,
                    child,
                });
            }
            DispatchAction::Cancel { worker } => {
                let child = children
                    .remove(&worker)
                    .ok_or_else(|| anyhow!("invalid orchestration directives"))?;
                plans.push(ActionPlan::Cancel { worker, child });
            }
        }
    }
    Ok(plans)
}

fn finish_batch(
    children: &mut BTreeMap<String, ChildSession>,
    outcomes: Vec<anyhow::Result<ActionOutcome>>,
) -> anyhow::Result<Vec<WorkerReport>> {
    let mut first_error = None;
    let mut reports = Vec::new();
    for outcome in outcomes {
        match outcome {
            Ok(mut outcome) => {
                if let Some(child) = outcome.child.take() {
                    children.insert(outcome.worker.clone(), child);
                }
                reports.push(WorkerReport {
                    worker: outcome.worker,
                    status: outcome.status,
                    text: outcome.text,
                });
            }
            Err(error) => {
                if first_error.is_none() {
                    first_error = Some(error);
                }
            }
        }
    }
    if let Some(error) = first_error {
        return Err(error);
    }
    Ok(reports)
}
