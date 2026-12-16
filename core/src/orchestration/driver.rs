use std::collections::BTreeMap;
use std::path::Path;

use acpc_protocol::orchestration::{LeadOutput, parse_directives};
use anyhow::{anyhow, ensure};
use tokio_util::sync::CancellationToken;

use crate::approvals::DecisionBroker;
use crate::local_events::LocalEventStore;
use crate::orchestration::answer::collect_answer;
use crate::orchestration::batch::{execute_middle_batch, execute_worker_batch};
use crate::orchestration::child::ChildSession;
use crate::orchestration::messages::{LEAD_ROLE, MIDDLE_ROLE, reports_payload, task_payload};
use crate::orchestration::projection::{
    OrchestrationUpdate, ProjectionSender, agent_text, deliver, expand_message, publish_active,
    scoped,
};
use crate::orchestration::usage_rollup::UsageRollup;
use crate::registry::Registry;
use crate::session::Session;

const MAX_ROUNDS: usize = 8;

#[derive(Clone, Copy)]
pub struct OrchestrationConfig<'a> {
    pub registry: &'a Registry,
    pub store: &'a LocalEventStore,
    pub local_cwd: &'a Path,
    pub middle: Option<&'a str>,
    pub middle_model: Option<&'a str>,
    pub worker: &'a str,
    pub worker_model: Option<&'a str>,
}

pub fn consumer_subscription_warning(
    registry: &Registry,
    middle: Option<&str>,
    worker: &str,
) -> Option<String> {
    let mut flagged = Vec::new();
    if let Some(id) = middle
        && registry
            .harness(id)
            .is_ok_and(|harness| harness.consumer_subscription())
    {
        flagged.push(id);
    }
    if registry
        .harness(worker)
        .is_ok_and(|harness| harness.consumer_subscription())
        && !flagged.contains(&worker)
    {
        flagged.push(worker);
    }
    if flagged.is_empty() {
        return None;
    }
    Some(format!(
        "Warning: downstream harness(es) [{}] are marked consumer_subscription; verify provider Terms of Service before automated delegation.",
        flagged.join(", ")
    ))
}

#[derive(Default)]
pub struct OrchestrationSession {
    children: BTreeMap<String, ChildSession>,
}

impl OrchestrationSession {
    pub async fn run_turn(
        &mut self,
        lead: &mut Session,
        config: OrchestrationConfig<'_>,
        text: &str,
        mut output: impl AsyncFnMut(OrchestrationUpdate) -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        config.registry.harness(config.worker)?;
        if let Some(middle) = config.middle {
            config.registry.harness(middle)?;
        }
        let (tx, mut receiver) = tokio::sync::mpsc::channel(32);
        let sender = ProjectionSender {
            tx,
            broker: None,
            cancellation: CancellationToken::new(),
        };
        let mut usage = UsageRollup::new(lead.native_id.clone());
        let cycle = run_root_cycle(lead, config, text, &mut self.children, sender);
        tokio::pin!(cycle);
        loop {
            tokio::select! {
                biased;
                event = receiver.recv() => match event {
                    Some(event) => {
                        deliver(event, &mut usage, &mut output).await?;
                    }
                    None => return cycle.await,
                },
                result = &mut cycle => {
                    while let Ok(event) = receiver.try_recv() {
                        deliver(event, &mut usage, &mut output).await?;
                    }
                    return result;
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn run_turn_to_store(
        &mut self,
        lead: &mut Session,
        config: OrchestrationConfig<'_>,
        text: &str,
        store: &LocalEventStore,
        logical_session_id: uuid::Uuid,
        broker: DecisionBroker,
        cancellation: CancellationToken,
    ) -> anyhow::Result<()> {
        config.registry.harness(config.worker)?;
        if let Some(middle) = config.middle {
            config.registry.harness(middle)?;
        }
        let (tx, mut receiver) = tokio::sync::mpsc::channel(32);
        let sender = ProjectionSender {
            tx,
            broker: Some(broker),
            cancellation,
        };
        let mut usage = UsageRollup::new(lead.native_id.clone());
        let cycle = run_root_cycle(lead, config, text, &mut self.children, sender);
        tokio::pin!(cycle);
        loop {
            tokio::select! {
                biased;
                event = receiver.recv() => match event {
                    Some(event) => {
                        let events = expand_message(event, &mut usage)
                            .into_iter()
                            .map(|update| acpc_protocol::events::Event::OrchestrationUpdate {
                                session_id: update.session_id,
                                update: update.update,
                            })
                            .collect();
                        store.append_batch(logical_session_id, events).await?;
                    }
                    None => return cycle.await,
                },
                result = &mut cycle => {
                    while let Ok(event) = receiver.try_recv() {
                        let events = expand_message(event, &mut usage)
                            .into_iter()
                            .map(|update| acpc_protocol::events::Event::OrchestrationUpdate {
                                session_id: update.session_id,
                                update: update.update,
                            })
                            .collect();
                        store.append_batch(logical_session_id, events).await?;
                    }
                    return result;
                }
            }
        }
    }

    pub async fn shutdown(self) {
        for child in self.children.into_values() {
            child.shutdown().await;
        }
    }
}

pub async fn orchestrate_turn(
    lead: &mut Session,
    config: OrchestrationConfig<'_>,
    text: &str,
    output: impl AsyncFnMut(OrchestrationUpdate) -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    let mut session = OrchestrationSession::default();
    let result = session.run_turn(lead, config, text, output).await;
    session.shutdown().await;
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
        ensure!(
            !sender.cancellation.is_cancelled(),
            "orchestration turn cancelled"
        );
        let answer = collect_answer(lead, &prompt, &root_scope, &sender).await?;
        ensure!(
            !sender.cancellation.is_cancelled(),
            "orchestration turn cancelled"
        );
        match parse_directives(&answer)? {
            LeadOutput::Final => {
                publish_active(&sender, scoped(&root_scope, agent_text(&answer))).await?;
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
                ensure!(
                    !sender.cancellation.is_cancelled(),
                    "orchestration turn cancelled"
                );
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
        ensure!(
            !sender.cancellation.is_cancelled(),
            "orchestration turn cancelled"
        );
        let answer = {
            let native = child
                .native
                .as_mut()
                .ok_or_else(|| anyhow!("orchestrated child is closed"))?;
            collect_answer(native, &prompt, &scope, sender).await?
        };
        ensure!(
            !sender.cancellation.is_cancelled(),
            "orchestration turn cancelled"
        );
        match parse_directives(&answer)? {
            LeadOutput::Final => return Ok(answer),
            LeadOutput::Dispatch(batch) => {
                rounds += 1;
                ensure!(rounds <= MAX_ROUNDS, "orchestration dispatch round limit");
                let reports =
                    execute_worker_batch(&mut child.children, batch, config, &scope, sender)
                        .await?;
                ensure!(
                    !sender.cancellation.is_cancelled(),
                    "orchestration turn cancelled"
                );
                prompt = reports_payload(&reports)?;
            }
        }
    }
}
