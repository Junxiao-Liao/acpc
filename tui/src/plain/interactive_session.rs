use std::ops::ControlFlow;

use acpc_core::approvals::DecisionBroker;
use acpc_core::orchestration::{OrchestrationConfig, OrchestrationSession};
use acpc_core::turn_queue::{QueuedTurn, TurnQueue};
use acpc_core::{LocalEventStore, Session};
use acpc_protocol::events::Event;
use rust_i18n::t;
use serde_json::Value;
use uuid::Uuid;

use super::approvals::{TurnInput, run_queued_turn, submit_interactive};
use super::commands::{
    handle_login_command, handle_tier_effort_command, handle_tier_model_command, split_tier_prefix,
};
use super::control_commands::{
    handle_detail_command, handle_effort_command, handle_export_command, handle_model_command,
    reset_orchestration_after_switch,
};
use super::orchestrated_turn::OrchestratedTurn;
use super::terminal::display_text;
use crate::bridge::controller::handle_bridge_command;
use crate::cli::terminal_output::write_stderr_line;
use crate::remote_bridge::{BridgeCommand, LiveBridge};
use crate::strings::cli;
use crate::terminal_bridge_commands::{
    PlainBridgeFrontEnd, handle_switch, open_plain_bridge, recv_bridge,
};
use crate::terminal_input::TerminalInput;
use crate::terminal_session::TerminalSessionContext;
use crate::terminal_text::TerminalText;

pub(super) struct InteractiveSession<'a> {
    session: &'a mut Session,
    store: &'a LocalEventStore,
    logical_session_id: Uuid,
    context: &'a mut TerminalSessionContext,
    bridge: Option<LiveBridge>,
    lines: TerminalInput,
    broker: DecisionBroker,
    active_mode: Option<String>,
    queue: TurnQueue,
    orch_session: OrchestrationSession,
    deferred_switch: Option<String>,
}

enum IdleInput {
    Line(Option<String>),
    Bridge(BridgeCommand),
    Interrupt,
    HarnessIdle(anyhow::Result<Option<Value>>),
}

type SessionProgress = ControlFlow<anyhow::Result<()>>;

impl<'a> InteractiveSession<'a> {
    pub(super) async fn open(
        session: &'a mut Session,
        store: &'a LocalEventStore,
        logical_session_id: Uuid,
        context: &'a mut TerminalSessionContext,
    ) -> anyhow::Result<Self> {
        let bridge = Box::pin(open_plain_bridge(
            session,
            store,
            logical_session_id,
            context,
        ))
        .await;
        let lines = TerminalInput::new()?;
        let broker = DecisionBroker::new(store.clone(), logical_session_id);
        let active_mode = initial_approval_mode(session, store).await;
        if let Some(mode) = active_mode.as_deref() {
            broker
                .set_policy(session.controls().classify_mode(mode))
                .await;
        }
        Ok(Self {
            session,
            store,
            logical_session_id,
            context,
            bridge,
            lines,
            broker,
            active_mode,
            queue: TurnQueue::new(store.clone(), logical_session_id),
            orch_session: OrchestrationSession::default(),
            deferred_switch: None,
        })
    }

    pub(super) async fn run(mut self) -> anyhow::Result<()> {
        let outcome = loop {
            if let ControlFlow::Break(outcome) = self.advance().await? {
                break outcome;
            }
        };
        if let Some(bridge) = self.bridge {
            bridge.cancel.cancel();
        }
        self.orch_session.shutdown().await;
        outcome
    }

    async fn advance(&mut self) -> anyhow::Result<SessionProgress> {
        if let Some(turn) = self.queue.begin_next().await? {
            return self.run_turn(&turn).await;
        }
        if let Some(command) = self.deferred_switch.take() {
            self.switch_harness(&command).await;
            return Ok(ControlFlow::Continue(()));
        }
        let input = self.next_idle_input().await?;
        Ok(self.handle_idle_input(input).await)
    }

    async fn run_turn(&mut self, turn: &QueuedTurn) -> anyhow::Result<SessionProgress> {
        let input_locked = self.deferred_switch.is_some();
        let input = TurnInput {
            store: self.store,
            logical_session_id: self.logical_session_id,
            queue: &self.queue,
            broker: &self.broker,
        };
        let result = if let Some(active) = self.context.orchestration.as_ref() {
            let registry = self.store.load_registry().await?;
            let orchestrated = OrchestratedTurn {
                session: self.session,
                orch_session: &mut self.orch_session,
                config: OrchestrationConfig {
                    registry: &registry,
                    store: self.store,
                    local_cwd: &self.context.local_cwd,
                    active,
                    approval_mode: self.active_mode.as_deref(),
                },
                turn,
                input,
                workers: &self.context.workers,
                detail_full: &self.context.detail_full,
            };
            Box::pin(orchestrated.run(&mut self.lines, input_locked)).await
        } else {
            let mut text = TerminalText::default();
            Box::pin(run_queued_turn(
                self.session,
                turn,
                &mut self.lines,
                input,
                input_locked,
                |update| display_text(&text.push(&update)),
            ))
            .await
        };
        match result {
            Ok(Some(command)) => self.deferred_switch = Some(command),
            Ok(None) => {}
            Err(error) => {
                let _ = self.queue.discard_waiting().await;
                return Ok(ControlFlow::Break(Err(error)));
            }
        }
        Ok(ControlFlow::Continue(()))
    }

    async fn next_idle_input(&mut self) -> anyhow::Result<IdleInput> {
        Ok(tokio::select! {
            biased;
            Some(cmd) = recv_bridge(&mut self.bridge) => IdleInput::Bridge(cmd),
            _ = tokio::signal::ctrl_c() => IdleInput::Interrupt,
            idle = self.session.receive_idle_update() => IdleInput::HarnessIdle(idle),
            line = self.lines.next_line() => IdleInput::Line(line?),
        })
    }

    async fn handle_idle_input(&mut self, input: IdleInput) -> SessionProgress {
        match input {
            IdleInput::Interrupt | IdleInput::Line(None) => return ControlFlow::Break(Ok(())),
            IdleInput::HarnessIdle(Err(error)) => {
                return ControlFlow::Break(Err(anyhow::anyhow!(
                    t!(cli::PLAIN_SESSION_ENDED, error = format!("{error:#}")).to_string()
                )));
            }
            IdleInput::HarnessIdle(Ok(Some(update))) => {
                let _ = self
                    .store
                    .append(self.logical_session_id, Event::AgentUpdate { update })
                    .await;
            }
            IdleInput::HarnessIdle(Ok(None)) => {}
            IdleInput::Bridge(cmd) => self.run_bridge_command(cmd).await,
            IdleInput::Line(Some(line)) => self.handle_line(line).await,
        }
        ControlFlow::Continue(())
    }

    async fn run_bridge_command(&mut self, cmd: BridgeCommand) {
        let previous_harness = self.context.current_harness.clone();
        Box::pin(handle_bridge_command(
            cmd,
            &mut PlainBridgeFrontEnd {
                session: self.session,
                store: self.store,
                logical_session_id: self.logical_session_id,
                queue: &self.queue,
                broker: &mut self.broker,
                context: self.context,
            },
        ))
        .await;
        reset_orchestration_after_switch(&previous_harness, self.context, &mut self.orch_session)
            .await;
    }

    async fn switch_harness(&mut self, command: &str) {
        let previous_harness = self.context.current_harness.clone();
        handle_switch(
            self.session,
            self.store,
            self.logical_session_id,
            self.context,
            command,
            &mut self.broker,
        )
        .await;
        reset_orchestration_after_switch(&previous_harness, self.context, &mut self.orch_session)
            .await;
    }

    async fn handle_line(&mut self, line: String) {
        if line.trim().is_empty() {
            return;
        }
        if line.starts_with("/switch ") {
            self.switch_harness(&line).await;
        } else if let Some(argument) = slash_command_argument(&line, "/model") {
            self.change_model(argument).await;
        } else if let Some(argument) = slash_command_argument(&line, "/effort") {
            self.change_effort(argument).await;
        } else if let Some(argument) = slash_command_argument(&line, "/detail") {
            handle_detail_command(self.context, argument);
        } else if let Some(argument) = slash_command_argument(&line, "/export") {
            handle_export_command(self.store, self.logical_session_id, argument).await;
        } else if line == "/login" {
            handle_login_command(self.store, self.context).await;
        } else if line.starts_with('/') {
            write_stderr_line(t!(cli::PLAIN_UNKNOWN_SLASH_HINT));
        } else {
            submit_interactive(&self.queue, line).await;
        }
    }

    async fn change_model(&mut self, argument: &str) {
        let (tier, rest) = split_tier_prefix(argument);
        if let Some(tier) = tier {
            handle_tier_model_command(self.store, self.context, tier, rest).await;
        } else {
            handle_model_command(self.session, self.store, self.context, argument).await;
        }
    }

    async fn change_effort(&mut self, argument: &str) {
        let (tier, rest) = split_tier_prefix(argument);
        if let Some(tier) = tier {
            handle_tier_effort_command(self.store, self.context, tier, rest).await;
        } else {
            handle_effort_command(self.session, self.store, self.logical_session_id, argument)
                .await;
        }
    }
}

async fn initial_approval_mode(session: &Session, store: &LocalEventStore) -> Option<String> {
    let session_mode = session.approval_policy().map(str::to_owned).or_else(|| {
        session
            .controls()
            .mode_option()
            .and_then(|option| option.current_value_str().map(str::to_owned))
    });
    if session_mode.is_some() {
        return session_mode;
    }
    store
        .load_settings()
        .await
        .ok()
        .map(|settings| settings.approval_mode)
        .filter(|mode| !mode.trim().is_empty())
}

fn slash_command_argument<'a>(line: &'a str, command: &str) -> Option<&'a str> {
    let rest = line.strip_prefix(command)?;
    (rest.is_empty() || rest.starts_with(' ')).then(|| rest.trim())
}
