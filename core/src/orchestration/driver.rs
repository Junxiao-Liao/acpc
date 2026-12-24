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

fn essential_update(update: &serde_json::Value) -> bool {
    matches!(
        update
            .get("sessionUpdate")
            .and_then(serde_json::Value::as_str),
        Some(
            "session_message"
                | "subagent_update"
                | "available_commands_update"
                | "current_model_update"
                | "current_mode_update"
                | "config_option_update",
        )
    )
}

fn capped_updates(
    event: ProjectionMessage,
    usage: &mut UsageRollup,
    budget: &mut ProjectionBudget,
) -> Vec<OrchestrationUpdate> {
    let expanded = expand_message(event, usage);
    let mut admitted = Vec::with_capacity(expanded.len());
    let mut dropped = false;
    for update in expanded {
        if budget.admit(&update) {
            admitted.push(update);
        } else {
            dropped = true;
        }
    }
    if dropped && !budget.truncation_notice_sent {
        budget.truncation_notice_sent = true;
        if let Some(first) = admitted.first() {
            admitted.push(OrchestrationUpdate {
                session_id: first.session_id.clone(),
                update: serde_json::json!({
                    "sessionUpdate":"session_notice",
                    "message": t!(PROJECTION_BOUND_NOTICE).to_string()
                }),
            });
        }
    }
    admitted
}

fn capped_events(
    event: ProjectionMessage,
    usage: &mut UsageRollup,
    budget: &mut ProjectionBudget,
) -> Vec<acpc_protocol::events::Event> {
    capped_updates(event, usage, budget)
        .into_iter()
        .map(|update| acpc_protocol::events::Event::OrchestrationUpdate {
            session_id: update.session_id,
            update: update.update,
        })
        .collect()
}

fn is_text_orchestration_event(event: &acpc_protocol::events::Event) -> bool {
    let acpc_protocol::events::Event::OrchestrationUpdate { update, .. } = event else {
        return false;
    };
    matches!(
        update
            .get("sessionUpdate")
            .and_then(serde_json::Value::as_str),
        Some("agent_message_chunk" | "agent_thought_chunk")
    )
}

fn control_update(update: &serde_json::Value) -> bool {
    matches!(
        update
            .get("sessionUpdate")
            .and_then(serde_json::Value::as_str),
        Some(
            "available_commands_update"
                | "current_model_update"
                | "current_mode_update"
                | "config_option_update"
        )
    )
}

async fn apply_control_events(
    events: &[acpc_protocol::events::Event],
    root_scope: &str,
    shared_controls: &Arc<RwLock<SessionControls>>,
) {
    let applies = events.iter().any(|event| {
        matches!(
            event,
            acpc_protocol::events::Event::OrchestrationUpdate { session_id, update }
                if session_id == root_scope && control_update(update)
        )
    });
    if !applies {
        return;
    }
    let mut controls = shared_controls.write().await;
    for event in events {
        if let acpc_protocol::events::Event::OrchestrationUpdate { session_id, update } = event
            && session_id == root_scope
            && control_update(update)
        {
            controls.apply_session_update(update);
        }
    }
}

async fn write_orchestration_events(
    store: &LocalEventStore,
    logical_session_id: uuid::Uuid,
    events: Vec<acpc_protocol::events::Event>,
) -> anyhow::Result<()> {
    if events.len() == 1 && is_text_orchestration_event(&events[0]) {
        if let Some(event) = events.into_iter().next() {
            store.enqueue_text(logical_session_id, event).await?;
        }
        return Ok(());
    }
    store.append_batch(logical_session_id, events).await?;
    Ok(())
}

fn usage_for<'a>(usage: &'a mut Option<UsageRollup>, root_id: &str) -> &'a mut UsageRollup {
    if usage
        .as_ref()
        .is_none_or(|rollup| !rollup.has_root(root_id))
    {
        *usage = Some(UsageRollup::new(root_id.to_owned()));
    }
    match usage.as_mut() {
        Some(rollup) => rollup,
        None => unreachable!("usage rollup initialized"),
    }
}

async fn output_updates(
    updates: Vec<OrchestrationUpdate>,
    output: &mut impl AsyncFnMut(OrchestrationUpdate) -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    for update in updates {
        output(update).await?;
    }
    Ok(())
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
        .run_turn(lead, config, text, root_scope, broker, cancellation, output)
        .await;
    session.shutdown().await;
    result
}

impl OrchestrationSession {
    #[allow(clippy::too_many_arguments)]
    pub async fn run_turn(
        &mut self,
        lead: &mut Session,
        config: OrchestrationConfig<'_>,
        text: &str,
        root_scope: &str,
        broker: Option<DecisionBroker>,
        cancellation: CancellationToken,
        mut output: impl AsyncFnMut(OrchestrationUpdate) -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        validate_config(config)?;
        let (tx, mut receiver) = tokio::sync::mpsc::channel(PROJECTION_CHANNEL_CAPACITY);
        let turn_cancellation = cancellation.child_token();
        let sender = ProjectionSender {
            tx,
            broker,
            cancellation: turn_cancellation.clone(),
        };
        let prepared = self.prepare_root(lead, config, text).await?;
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

    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn run_turn_to_store(
        &mut self,
        lead: &mut Session,
        config: OrchestrationConfig<'_>,
        text: &str,
        store: &LocalEventStore,
        logical_session_id: uuid::Uuid,
        broker: DecisionBroker,
        cancellation: CancellationToken,
        steering: Option<&mut PromptSteering>,
        shared_controls: Arc<RwLock<SessionControls>>,
    ) -> anyhow::Result<()> {
        validate_config(config)?;
        let (tx, mut receiver) = tokio::sync::mpsc::channel(PROJECTION_CHANNEL_CAPACITY);
        let turn_cancellation = cancellation.child_token();
        let sender = ProjectionSender {
            tx,
            broker: Some(broker),
            cancellation: turn_cancellation.clone(),
        };
        let prepared = self.prepare_root(lead, config, text).await?;
        let bootstrap_attempt = prepared.bootstrap_attempt;
        let root_scope = logical_session_id.to_string();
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

    async fn prepare_root(
        &mut self,
        lead: &Session,
        config: OrchestrationConfig<'_>,
        text: &str,
    ) -> anyhow::Result<PreparedRoot> {
        let control = self.control_for(lead).await?;
        self.control = Some(control.clone());
        let runtime = RuntimeOrchestration {
            registry: config.registry.clone(),
            store: config.store.clone(),
            local_cwd: config.local_cwd.to_path_buf(),
            active: config.active.clone(),
            approval_mode: config.approval_mode.map(str::to_owned),
        };
        let (prompt, bootstrap_attempt) = self.root_prompt(lead, config.active, text)?;
        let fallback_enabled = lead
            .delegation
            .as_ref()
            .is_none_or(|delegation| delegation.channel != DelegationChannel::Mcp);
        Ok(PreparedRoot {
            control,
            runtime,
            prompt,
            fallback_enabled,
            bootstrap_attempt,
        })
    }

    async fn control_for(&mut self, lead: &Session) -> anyhow::Result<SubagentControl> {
        if let Some(control) = lead.delegation_control() {
            if self
                .control
                .as_ref()
                .is_some_and(|existing| !existing.same_control(&control))
                && let Some(old) = self.control.take()
            {
                old.shutdown_children().await;
            }
            return Ok(control);
        }
        if self.control.is_none() {
            self.control = Some(SubagentControl::new());
        }
        match &self.control {
            Some(control) => Ok(control.clone()),
            None => unreachable!("fallback control initialized"),
        }
    }

    fn root_prompt(
        &mut self,
        lead: &Session,
        active: &ActiveOrchestration,
        text: &str,
    ) -> anyhow::Result<(String, bool)> {
        if self.root_bootstrapped {
            return Ok((text.to_owned(), false));
        }
        self.root_bootstrapped = true;
        let instructions = match lead.delegation.as_ref() {
            Some(delegation) if delegation.bootstrap_pending => delegation.instructions.clone(),
            Some(_) => String::new(),
            None => role_prompt(
                OrchestrationTier::Lead,
                active,
                DelegationChannel::Fallback,
                "",
            )?,
        };
        let prompt = if instructions.is_empty() {
            text.to_owned()
        } else {
            first_prompt(&instructions, text)?
        };
        Ok((prompt, true))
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
