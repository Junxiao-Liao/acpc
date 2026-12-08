use std::collections::BTreeMap;
use std::path::Path;

use acpc_protocol::orchestration::{LeadOutput, parse_directives};
use anyhow::{anyhow, ensure};

use crate::orchestration::answer::collect_answer;
use crate::orchestration::batch::{execute_middle_batch, execute_worker_batch};
use crate::orchestration::child::ChildSession;
use crate::orchestration::messages::{LEAD_ROLE, MIDDLE_ROLE, reports_payload, task_payload};
use crate::orchestration::projection::{
    OrchestrationUpdate, ProjectionSender, agent_text, deliver, publish, scoped,
};
use crate::orchestration::usage_rollup::UsageRollup;
use crate::registry::Registry;
use crate::session::Session;

const MAX_ROUNDS: usize = 8;

#[derive(Clone, Copy)]
pub struct OrchestrationConfig<'a> {
    pub registry: &'a Registry,
    pub local_cwd: &'a Path,
    pub middle: Option<&'a str>,
    pub worker: &'a str,
}

pub async fn orchestrate_turn(
    lead: &mut Session,
    config: OrchestrationConfig<'_>,
    text: &str,
    mut output: impl AsyncFnMut(OrchestrationUpdate) -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    config.registry.harness(config.worker)?;
    if let Some(middle) = config.middle {
        config.registry.harness(middle)?;
    }
    let mut children = BTreeMap::new();
    let (sender, mut receiver) = tokio::sync::mpsc::channel(32);
    let mut usage = UsageRollup::new(lead.native_id.clone());
    let result = {
        let cycle = run_root_cycle(lead, config, text, &mut children, sender);
        tokio::pin!(cycle);
        'delivery: loop {
            tokio::select! {
                biased;
                event = receiver.recv() => match event {
                    Some(event) => {
                        if let Err(error) = deliver(event, &mut usage, &mut output).await {
                            break 'delivery Err(error);
                        }
                    }
                    None => break 'delivery cycle.await,
                },
                result = &mut cycle => {
                    while let Ok(event) = receiver.try_recv() {
                        if let Err(error) = deliver(event, &mut usage, &mut output).await {
                            break 'delivery Err(error);
                        }
                    }
                    break 'delivery result;
                }
            }
        }
    };
    for child in children.into_values() {
        child.shutdown().await;
    }
    result
}

async fn run_root_cycle(
    lead: &mut Session,
    config: OrchestrationConfig<'_>,
    text: &str,
    children: &mut BTreeMap<String, ChildSession>,
    sender: ProjectionSender,
) -> anyhow::Result<()> {
    let root_scope = lead.native_id.clone();
    let mut prompt = task_payload(LEAD_ROLE, text)?;
    let mut rounds = 0;
    loop {
        let answer = collect_answer(lead, &prompt, &root_scope, &sender).await?;
        match parse_directives(&answer)? {
            LeadOutput::Final => {
                publish(&sender, scoped(&root_scope, agent_text(&answer))).await?;
                return Ok(());
            }
            LeadOutput::Dispatch(batch) => {
                rounds += 1;
                ensure!(rounds <= MAX_ROUNDS, "orchestration dispatch round limit");
                let reports = if config.middle.is_some() {
                    execute_middle_batch(children, batch, config, &root_scope, &sender).await?
                } else {
                    execute_worker_batch(children, batch, config, &root_scope, &sender).await?
                };
                prompt = reports_payload(&reports)?;
            }
        }
    }
}

pub(super) async fn run_middle_inner(
    child: &mut ChildSession,
    config: OrchestrationConfig<'_>,
    task: &str,
    sender: &ProjectionSender,
) -> anyhow::Result<String> {
    let scope = child.projection_id.clone();
    let mut prompt = task_payload(MIDDLE_ROLE, task)?;
    let mut rounds = 0;
    loop {
        let answer = {
            let native = child
                .native
                .as_mut()
                .ok_or_else(|| anyhow!("orchestrated child is closed"))?;
            collect_answer(native, &prompt, &scope, sender).await?
        };
        match parse_directives(&answer)? {
            LeadOutput::Final => return Ok(answer),
            LeadOutput::Dispatch(batch) => {
                rounds += 1;
                ensure!(rounds <= MAX_ROUNDS, "orchestration dispatch round limit");
                let reports =
                    execute_worker_batch(&mut child.children, batch, config, &scope, sender)
                        .await?;
                prompt = reports_payload(&reports)?;
            }
        }
    }
}
