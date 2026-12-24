use std::path::Path;
use std::sync::Arc;

use acpc_protocol::capabilities::SessionControls;
use rust_i18n::t;
use tokio::sync::RwLock;
use tokio_util::sync::CancellationToken;

use crate::approvals::DecisionBroker;
use crate::local_events::LocalEventStore;
use crate::orchestration::control::{RuntimeOrchestration, SubagentControl};
use crate::orchestration::policy::{
    DelegationChannel, OrchestrationTier, first_prompt, role_prompt,
};
use crate::orchestration::projection::{
    OrchestrationUpdate, ProjectionMessage, ProjectionSender, expand_message,
};
use crate::orchestration::root_turn::{PreparedRoot, run_root};
use crate::orchestration::strings::{CONSUMER_SUBSCRIPTION_WARNING, PROJECTION_BOUND_NOTICE};
use crate::orchestration::usage_rollup::UsageRollup;
use crate::registry::{ActiveOrchestration, Registry};
use crate::session::{PromptSteering, Session};

mod dispatch;
mod step;

use dispatch::{
    apply_control_events, capped_events, capped_updates, essential_update, output_updates, usage_for,
    write_orchestration_events,
};

pub const MAX_TURN_EVENTS: usize = 32768;
const MAX_ESSENTIAL_OVERFLOW_EVENTS: usize = 512;
const PROJECTION_CHANNEL_CAPACITY: usize = 4096;

#[derive(Clone, Copy)]
pub struct OrchestrationConfig<'a> {
    pub registry: &'a Registry,
    pub store: &'a LocalEventStore,
    pub local_cwd: &'a Path,
    pub active: &'a ActiveOrchestration,
    pub approval_mode: Option<&'a str>,
}

pub struct TurnRequest<'a> {
    pub config: OrchestrationConfig<'a>,
    pub text: &'a str,
    pub root_scope: &'a str,
    pub broker: Option<DecisionBroker>,
    pub cancellation: CancellationToken,
}

pub(crate) struct StoreTurnRequest<'a> {
    pub config: OrchestrationConfig<'a>,
    pub text: &'a str,
    pub store: &'a LocalEventStore,
    pub logical_session_id: uuid::Uuid,
    pub broker: DecisionBroker,
    pub cancellation: CancellationToken,
    pub steering: Option<&'a mut PromptSteering>,
    pub shared_controls: Arc<RwLock<SessionControls>>,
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
    Some(
        t!(
            CONSUMER_SUBSCRIPTION_WARNING,
            harnesses = flagged.join(", ")
        )
        .to_string(),
    )
}

#[derive(Default)]
pub struct OrchestrationSession {
    control: Option<SubagentControl>,
    usage: Option<UsageRollup>,
    root_bootstrapped: bool,
}

struct ProjectionBudget {
    count: usize,
    essential_overflow: usize,
    truncation_notice_sent: bool,
}

impl ProjectionBudget {
    fn admit(&mut self, update: &OrchestrationUpdate) -> bool {
        if self.count < MAX_TURN_EVENTS {
            self.count += 1;
            return true;
        }
        if essential_update(&update.update)
            && self.essential_overflow < MAX_ESSENTIAL_OVERFLOW_EVENTS
        {
            self.essential_overflow += 1;
            return true;
        }
        false
    }
}

pub async fn orchestrate_turn(
    lead: &mut Session,
    config: OrchestrationConfig<'_>,
    text: &str,
    root_scope: &str,
    broker: Option<DecisionBroker>,
    cancellation: CancellationToken,
    output: impl AsyncFnMut(OrchestrationUpdate) -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    let mut session = OrchestrationSession::default();
    let result = session
        .run_turn(
            lead,
            TurnRequest {
                config,
                text,
                root_scope,
                broker,
                cancellation,
            },
            output,
        )
        .await;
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
        } = request;
        validate_config(config)?;
        let (tx, mut receiver) = tokio::sync::mpsc::channel(PROJECTION_CHANNEL_CAPACITY);
        let turn_cancellation = cancellation.child_token();
        let sender = ProjectionSender {
            tx,
            broker,
            cancellation: turn_cancellation.clone(),
        };
        let prepared = self.prepare_root(lead, config, text, root_scope).await?;
        let bootstrap_attempt = prepared.bootstrap_attempt;
        let usage = usage_for(&mut self.usage, root_scope);
        let mut budget = ProjectionBudget {
            count: 0,
            essential_overflow: 0,
            truncation_notice_sent: false,
        };
        let mut output_error = None::<anyhow::Error>;
        let cycle = run_root(lead, prepared, root_scope, sender, None);
        tokio::pin!(cycle);
        loop {
            tokio::select! {
                biased;
                event = receiver.recv() => match event {
                    Some(event) => {
                        let updates = capped_updates(event, usage, &mut budget);
                        if output_error.is_none()
                            && let Err(error) = output_updates(updates, &mut output).await
                        {
                            turn_cancellation.cancel();
                            output_error = Some(error);
                        }
                    }
                    None => {
                        let result = cycle.await;
                        let result = match output_error {
                            Some(error) => Err(error),
                            None => result,
                        };
                        if result.is_err() && bootstrap_attempt {
                            self.root_bootstrapped = false;
                        }
                        return result;
                    }
                },
                result = &mut cycle => {
                    while let Ok(event) = receiver.try_recv() {
                        let updates = capped_updates(event, usage, &mut budget);
                        if output_error.is_none()
                            && let Err(error) = output_updates(updates, &mut output).await
                        {
                            turn_cancellation.cancel();
                            output_error = Some(error);
                        }
                    }
                    let result = match output_error {
                        Some(error) => Err(error),
                        None => result,
                    };
                    if result.is_err() && bootstrap_attempt {
                        self.root_bootstrapped = false;
                    }
                    return result;
                }
            }
        }
    }

    pub(crate) async fn run_turn_to_store(
        &mut self,
        lead: &mut Session,
        request: StoreTurnRequest<'_>,
    ) -> anyhow::Result<()> {
        let StoreTurnRequest {
            config,
            text,
            store,
            logical_session_id,
            broker,
            cancellation,
            steering,
            shared_controls,
        } = request;
        validate_config(config)?;
        let (tx, mut receiver) = tokio::sync::mpsc::channel(PROJECTION_CHANNEL_CAPACITY);
        let turn_cancellation = cancellation.child_token();
        let sender = ProjectionSender {
            tx,
            broker: Some(broker),
            cancellation: turn_cancellation.clone(),
        };
        let root_scope = logical_session_id.to_string();
        let prepared = self.prepare_root(lead, config, text, &root_scope).await?;
        let bootstrap_attempt = prepared.bootstrap_attempt;
        let usage = usage_for(&mut self.usage, &root_scope);
        let mut budget = ProjectionBudget {
            count: 0,
            essential_overflow: 0,
            truncation_notice_sent: false,
        };
        let mut write_failure = None::<anyhow::Error>;
        let cycle = run_root(lead, prepared, &root_scope, sender, steering);
        tokio::pin!(cycle);
        loop {
            tokio::select! {
                biased;
                event = receiver.recv() => match event {
                    Some(event) => {
                        let events = capped_events(event, usage, &mut budget);
                        apply_control_events(&events, &root_scope, &shared_controls).await;
                        if write_failure.is_none() && !events.is_empty()
                            && let Err(error) = write_orchestration_events(store, logical_session_id, events).await
                        {
                            turn_cancellation.cancel();
                            write_failure = Some(error);
                        }
                    }
                    None => {
                        let result = cycle.await;
                        let result = match write_failure {
                            Some(error) => Err(error),
                            None => result,
                        };
                        if result.is_err() && bootstrap_attempt {
                            self.root_bootstrapped = false;
                        }
                        return result;
                    }
                },
                result = &mut cycle => {
                    while let Ok(event) = receiver.try_recv() {
                        let events = capped_events(event, usage, &mut budget);
                        apply_control_events(&events, &root_scope, &shared_controls).await;
                        if write_failure.is_none() && !events.is_empty()
                            && let Err(error) = write_orchestration_events(store, logical_session_id, events).await
                        {
                            write_failure = Some(error);
                        }
                    }
                    let result = match write_failure {
                        Some(error) => Err(error),
                        None => result,
                    };
                    if result.is_err() && bootstrap_attempt {
                        self.root_bootstrapped = false;
                    }
                    return result;
                }
            }
        }
    }

    pub async fn shutdown(self) {
        if let Some(control) = self.control {
            control.shutdown_children().await;
        }
    }
}

fn validate_config(config: OrchestrationConfig<'_>) -> anyhow::Result<()> {
    config.registry.harness(&config.active.worker)?;
    if let Some(middle) = config.active.middle.as_deref() {
        config.registry.harness(middle)?;
    }
    Ok(())
}
