use std::path::Path;
use std::sync::Arc;

use acpc_protocol::orchestration::Tier;

use rust_i18n::t;

use crate::approvals::DecisionBroker;
use crate::local_events::LocalEventStore;
use crate::orchestration::boards::Boards;
use crate::orchestration::concurrency::AgentSlots;
use crate::orchestration::concurrency::SignsOfLife;
use crate::orchestration::control::{RuntimeOrchestration, SubagentControl};
use crate::orchestration::policy::{DelegationChannel, first_prompt, role_prompt};
use crate::orchestration::projection::{
    OrchestrationUpdate, ProjectionMessage, ProjectionSender, expand_message,
};
use crate::orchestration::root_turn::{PreparedRoot, run_root};
use crate::orchestration::strings::CONSUMER_SUBSCRIPTION_WARNING;
use crate::orchestration::usage_rollup::UsageRollup;
use crate::registry::{ActiveOrchestration, Registry};
use crate::research::AddedText;
use crate::session::{PromptSteering, Session};
use crate::turn_queue::{Cancellation, CancellationOrigin};

mod delivery;
mod dispatch;
mod step;

pub(crate) use delivery::{TurnUpdates, projection_channel};
use dispatch::{follow_lead_updates, output_updates, usage_for, write_orchestration_events};
pub(crate) use step::runtime_orchestration;

#[derive(Clone, Copy)]
pub struct OrchestrationConfig<'a> {
    pub registry: &'a Registry,
    pub store: &'a LocalEventStore,
    pub local_cwd: &'a Path,
    pub active: &'a ActiveOrchestration,
}

pub struct TurnRequest<'a> {
    pub config: OrchestrationConfig<'a>,
    pub text: &'a str,
    pub root_scope: &'a str,
    pub broker: Option<DecisionBroker>,
    pub cancellation: Cancellation,
    pub swarm: bool,
}

pub(crate) struct StoreTurnRequest<'a> {
    pub config: OrchestrationConfig<'a>,
    pub text: &'a str,
    pub store: &'a LocalEventStore,
    pub logical_session_id: uuid::Uuid,
    pub broker: DecisionBroker,
    pub cancellation: Cancellation,
    pub added_text: Arc<AddedText>,
    pub swarm: bool,
    pub steering: Option<&'a mut PromptSteering>,
}

pub fn consumer_subscription_warning(
    registry: &Registry,
    active: &ActiveOrchestration,
) -> Option<String> {
    let mut flagged: Vec<&str> = Vec::new();
    for candidate in active.middle.iter().chain(&active.worker) {
        let id = candidate.harness_id.as_str();
        let is_consumer = registry
            .harness(id)
            .is_ok_and(crate::registry::Harness::consumer_subscription);
        if is_consumer && !flagged.contains(&id) {
            flagged.push(id);
        }
    }
    (!flagged.is_empty()).then(|| {
        t!(
            CONSUMER_SUBSCRIPTION_WARNING,
            harnesses = flagged.join(", ")
        )
        .to_string()
    })
}

#[derive(Default)]
pub struct OrchestrationSession {
    control: Option<SubagentControl>,
    usage: Option<UsageRollup>,
    told_instructions: Option<String>,
    slots: Option<AgentSlots>,
    boards: Option<Boards>,
}

pub async fn orchestrate_turn(
    lead: &mut Session,
    request: TurnRequest<'_>,
    output: impl AsyncFnMut(OrchestrationUpdate) -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    let mut session = OrchestrationSession::default();
    let result = session.run_turn(lead, request, output).await;
    session.shutdown().await;
    result
}

impl OrchestrationSession {
    pub async fn run_turn(
        &mut self,
        lead: &mut Session,
        request: TurnRequest<'_>,
        mut output: impl AsyncFnMut(OrchestrationUpdate) -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        let TurnRequest {
            config,
            text,
            root_scope,
            broker,
            cancellation,
            swarm,
        } = request;
        validate_config(config)?;
        let (tx, receiver) = projection_channel();
        let turn_cancellation = cancellation.child();
        let sender = ProjectionSender {
            tx,
            broker,
            cancellation: turn_cancellation.clone(),
            signs_of_life: SignsOfLife::new(),
        };
        let prepared = self
            .prepare_root(lead, config, text, root_scope, swarm)
            .await?;
        let new_instructions = prepared.new_instructions.clone();
        let usage = usage_for(&mut self.usage, root_scope);
        let mut updates = TurnUpdates::new(receiver, usage);
        let cycle = updates.until_the_end_of(run_root(lead, prepared, root_scope, sender, None));
        let delivery = async {
            let mut failure = None;
            while let Some(updates) = updates.next().await {
                if failure.is_none()
                    && let Err(error) = output_updates(updates, &mut output).await
                {
                    turn_cancellation.cancel(CancellationOrigin::DeliveryOrStorageError);
                    failure = Some(error);
                }
            }
            failure
        };
        let (result, failure) = tokio::join!(cycle, delivery);
        let result = failure.map_or(result, Err);
        if result.is_ok()
            && let Some(instructions) = new_instructions
        {
            self.remember_instructions(lead, instructions);
        }
        result
    }

    pub(crate) async fn run_turn_to_store(
        &mut self,
        lead: &mut Session,
        request: StoreTurnRequest<'_>,
        mut follow_lead_update: impl AsyncFnMut(serde_json::Value) -> Vec<serde_json::Value>,
    ) -> anyhow::Result<()> {
        let StoreTurnRequest {
            config,
            text,
            store,
            logical_session_id,
            broker,
            cancellation,
            added_text,
            swarm,
            steering,
        } = request;
        validate_config(config)?;
        let (tx, receiver) = projection_channel();
        let turn_cancellation = cancellation.child();
        let sender = ProjectionSender {
            tx,
            broker: Some(broker),
            cancellation: turn_cancellation.clone(),
            signs_of_life: SignsOfLife::new(),
        };
        let root_scope = logical_session_id.to_string();
        let mut prepared = self
            .prepare_root(lead, config, text, &root_scope, swarm)
            .await?;
        prepared.added_text = added_text;
        let new_instructions = prepared.new_instructions.clone();
        let usage = usage_for(&mut self.usage, &root_scope);
        let mut updates = TurnUpdates::new(receiver, usage);
        let cycle =
            updates.until_the_end_of(run_root(lead, prepared, &root_scope, sender, steering));
        let delivery = async {
            let mut failure = None;
            while let Some(updates) = updates.next().await {
                let events =
                    follow_lead_updates(updates, &root_scope, &mut follow_lead_update).await;
                if failure.is_none()
                    && let Err(error) =
                        write_orchestration_events(store, logical_session_id, events).await
                {
                    turn_cancellation.cancel(CancellationOrigin::DeliveryOrStorageError);
                    failure = Some(error);
                }
            }
            failure
        };
        let (result, failure) = tokio::join!(cycle, delivery);
        let result = failure.map_or(result, Err);
        if result.is_ok()
            && let Some(instructions) = new_instructions
        {
            self.remember_instructions(lead, instructions);
        }
        result
    }

    pub async fn shutdown(self) {
        if let Some(control) = self.control {
            control.shutdown_children().await;
        }
    }
}

fn validate_config(config: OrchestrationConfig<'_>) -> anyhow::Result<()> {
    config
        .active
        .with_registered_harnesses(config.registry)
        .map(|_| ())
}
