use std::io::IsTerminal;
use std::ops::ControlFlow;

use acpc_core::approvals::DecisionBroker;
use acpc_core::handoff::{MessageToSend, prompt_with_owed_context};
use acpc_core::orchestration::{
    OrchestrationConfig, OrchestrationSession, is_swarm_command, swarm_task,
};
use acpc_core::research::parse_research_command;
use acpc_core::turn_queue::{QueuedTurn, TurnOutcome, TurnQueue};
use acpc_core::{
    LocalEventStore, ReopenedSession, SavedSession, Session, harness_must_start_again,
    harness_was_lost, history_write_failed, login_required, record_harness_loss,
    reopen_saved_session,
};
use acpc_protocol::events::Event;
use anyhow::ensure;
use rust_i18n::t;
use serde_json::{Value, json};
use tokio::sync::watch;
use uuid::Uuid;

use super::approvals::{
    RequestsAfterTurn, TurnChannels, TurnInput, run_queued_turn, submit_interactive,
};
use super::commands::{
    handle_login_command, handle_tier_effort_command, handle_tier_model_command, split_tier_prefix,
};
use super::control_commands::{
    handle_detail_command, handle_effort_command, handle_export_command, handle_model_command,
    slash_command_argument,
};
use super::orchestrated_turn::OrchestratedTurn;
use super::research::{QueuedResearch, queue_research};
use crate::bridge::controller::handle_bridge_command;
use crate::cli::terminal_output::{
    end_answer_line, end_answer_line_on_terminal, write_stderr_line,
};
use crate::plain::launch::write_opening_notices;
use crate::remote_bridge::{BridgeCommand, LiveBridge};
use crate::strings::{app, cli};
use crate::terminal_bridge_commands::{
    PlainBridgeFrontEnd, handle_switch, open_plain_bridge, recv_bridge, session_broker,
};
use crate::terminal_input::TerminalInput;
use crate::terminal_session::TerminalSessionContext;
use crate::terminal_text::TerminalText;
use crate::tui_app::commands::harness_lacks_command;

pub(super) struct InteractiveSession<'a> {
    session: &'a mut Session,
    store: &'a LocalEventStore,
    logical_session_id: Uuid,
    context: &'a mut TerminalSessionContext,
    bridge: Option<LiveBridge>,
    lines: TerminalInput,
    broker: DecisionBroker,
    queue: TurnQueue,
    orch_session: OrchestrationSession,
    harness_lost: bool,
    message_failed: bool,
}

enum IdleInput {
    Line(Option<String>),
    Bridge(BridgeCommand),
    Interrupt,
    HarnessIdle(anyhow::Result<Option<Value>>),
}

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
        let broker = session_broker(session, store, logical_session_id).await;
        Ok(Self {
            session,
            store,
            logical_session_id,
            context,
            bridge,
            lines,
            broker,
            queue: TurnQueue::new(store.clone(), logical_session_id),
            orch_session: OrchestrationSession::default(),
            harness_lost: false,
            message_failed: false,
        })
    }

    pub(super) async fn run(mut self) -> anyhow::Result<()> {
        let outcome = loop {
            match self.advance().await {
                Ok(ControlFlow::Continue(())) => {}
                Ok(ControlFlow::Break(())) => break Ok(()),
                Err(error) => break Err(error),
            }
        };
        if let Some(bridge) = self.bridge {
            bridge.close().await;
        }
        self.orch_session.shutdown().await;
        outcome?;
        ensure!(
            !self.message_failed || std::io::stdin().is_terminal(),
            t!(cli::PLAIN_MESSAGE_FAILED).into_owned()
        );
        Ok(())
    }

    async fn advance(&mut self) -> anyhow::Result<ControlFlow<()>> {
        if let Some(turn) = self.queue.begin_next().await? {
            if let Err(error) = Box::pin(self.reopen_if_lost()).await {
                let reason = format!("{error:#}");
                write_stderr_line(t!(cli::PLAIN_RECOVERY_FAILED, error = reason));
                self.message_failed = true;
                self.queue
                    .finish_with_reason(turn.id, TurnOutcome::Failed, Some(reason))
                    .await?;
                return Ok(ControlFlow::Continue(()));
            }
            self.run_turn(&turn).await?;
            return Ok(ControlFlow::Continue(()));
        }
        let input = self.next_idle_input().await?;
        self.handle_idle_input(input).await
    }

    async fn run_turn(&mut self, turn: &QueuedTurn) -> anyhow::Result<()> {
        end_answer_line()?;
        let mut requests = RequestsAfterTurn::default();
        let driven = self.drive_turn(turn, &mut requests).await;
        end_answer_line_on_terminal()?;
        if let Err(error) = driven {
            self.go_on_after(error)?;
        }
        if let Some(mode) = requests.mode {
            self.apply_requested_mode(&mode).await;
        }
        for (tier, candidate) in requests.candidates {
            self.context.adopt_candidate(tier, candidate);
        }
        if requests.commands.is_empty() {
            return Ok(());
        }
        for command in requests.commands {
            self.handle_line(command).await;
        }
        if let Some(bridge) = &self.bridge {
            bridge.show_controls(self.session.controls().clone());
        }
        Ok(())
    }

    fn go_on_after(&mut self, error: anyhow::Error) -> anyhow::Result<()> {
        let nobody_can_log_in = login_required(&error) && !std::io::stdin().is_terminal();
        if error.is::<std::io::Error>() || history_write_failed(&error) || nobody_can_log_in {
            return Err(error);
        }
        write_stderr_line(t!(cli::ERROR_LINE, error = format!("{error:#}")));
        self.harness_lost |= harness_must_start_again(&error);
        self.message_failed = true;
        Ok(())
    }

    async fn apply_requested_mode(&mut self, requested: &str) {
        if let Err(error) = self.session.set_mode(requested).await {
            write_stderr_line(t!(app::MODE_CHANGE_FAILED, error = error));
        }
        let Some(mode) = self.session.mode_in_effect() else {
            return;
        };
        self.broker.set_policy(self.session.decision_policy()).await;
        let update = json!({"sessionUpdate":"current_mode_update","currentModeId":mode});
        let _ = self
            .store
            .enqueue_update(self.logical_session_id, Event::AgentUpdate { update })
            .await;
    }

    async fn drive_turn(
        &mut self,
        turn: &QueuedTurn,
        requests: &mut RequestsAfterTurn,
    ) -> anyhow::Result<()> {
        let controls = watch::Sender::new(self.session.controls().clone());
        let channels = TurnChannels {
            lines: &mut self.lines,
            bridge: &mut self.bridge,
            context: &*self.context,
            requests,
        };
        let input = TurnInput {
            store: self.store,
            logical_session_id: self.logical_session_id,
            queue: &self.queue,
            broker: &self.broker,
            controls: &controls,
        };
        if let Some(request) = &turn.research {
            let research = QueuedResearch {
                session: self.session,
                context: self.context,
                turn,
                request,
                input,
            };
            return Box::pin(research.run(channels)).await;
        }
        let swarm = match swarm_task(&turn.text, self.context.orchestration.is_some()) {
            Ok(swarm) => swarm,
            Err(error) => {
                write_stderr_line(&error);
                let reason = Some(error.to_string());
                return self
                    .queue
                    .finish_with_reason(turn.id, TurnOutcome::Failed, reason)
                    .await;
            }
        };
        let message = MessageToSend {
            store: self.store,
            logical_session_id: self.logical_session_id,
            turn_id: Some(turn.id),
            local_cwd: Some(&self.context.local_cwd),
            text: swarm.as_deref().unwrap_or(&turn.text),
        };
        let text = match Box::pin(prompt_with_owed_context(self.session, message)).await {
            Ok(text) => text,
            Err(error) => {
                let _ = self.queue.finish(turn.id, TurnOutcome::Failed).await;
                return Err(error);
            }
        };
        let turn = &QueuedTurn {
            text,
            ..turn.clone()
        };
        let Some(active) = self.context.orchestration.as_ref() else {
            let mut text = TerminalText::default();
            return Box::pin(run_queued_turn(
                self.session,
                turn,
                channels,
                input,
                |update| text.show(&update),
            ))
            .await;
        };
        let registry = match self.store.load_registry().await {
            Ok(registry) => registry,
            Err(error) => {
                let _ = self.queue.finish(turn.id, TurnOutcome::Failed).await;
                return Err(error);
            }
        };
        let orchestrated = OrchestratedTurn {
            session: self.session,
            orch_session: &mut self.orch_session,
            config: OrchestrationConfig {
                registry: &registry,
                store: self.store,
                local_cwd: &self.context.local_cwd,
                active,
            },
            turn,
            swarm: swarm.is_some(),
            input,
            detail_full: &self.context.detail_full,
        };
        Box::pin(orchestrated.run(channels)).await
    }

    async fn next_idle_input(&mut self) -> anyhow::Result<IdleInput> {
        Ok(tokio::select! {
            biased;
            Some(cmd) = recv_bridge(&mut self.bridge) => IdleInput::Bridge(cmd),
            _ = tokio::signal::ctrl_c() => IdleInput::Interrupt,
            idle = self.session.receive_idle_update(), if !self.harness_lost => IdleInput::HarnessIdle(idle),
            line = self.lines.next_line() => IdleInput::Line(line?),
        })
    }

    async fn handle_idle_input(&mut self, input: IdleInput) -> anyhow::Result<ControlFlow<()>> {
        match input {
            IdleInput::Interrupt | IdleInput::Line(None) => return Ok(ControlFlow::Break(())),
            IdleInput::HarnessIdle(Err(error)) if harness_was_lost(&error) => {
                self.harness_lost = true;
                let notice = record_harness_loss(self.store, self.logical_session_id, &error).await;
                write_stderr_line(notice);
            }
            IdleInput::HarnessIdle(Err(error)) => {
                anyhow::bail!(t!(app::SESSION_STOPPED, error = format!("{error:#}")).to_string());
            }
            IdleInput::HarnessIdle(Ok(Some(update))) => {
                self.broker
                    .follow_harness_policy(self.session.decision_policy())
                    .await;
                let _ = self
                    .store
                    .enqueue_update(self.logical_session_id, Event::AgentUpdate { update })
                    .await;
            }
            IdleInput::HarnessIdle(Ok(None)) => {}
            IdleInput::Bridge(cmd) => self.run_bridge_command(cmd).await,
            IdleInput::Line(Some(line)) => self.handle_line(line).await,
        }
        Ok(ControlFlow::Continue(()))
    }

    async fn reopen_if_lost(&mut self) -> anyhow::Result<()> {
        if !self.harness_lost {
            return Ok(());
        }
        let registry = self.store.load_registry().await?;
        let ReopenedSession {
            session: mut reopened,
            harness_id,
        } = Box::pin(reopen_saved_session(SavedSession {
            store: self.store,
            registry: &registry,
            logical_session_id: self.logical_session_id,
            local_cwd: &self.context.local_cwd,
            forms: self.session.uses_forms(),
            orchestration: self.context.orchestration.clone(),
        }))
        .await?;
        reopened
            .record_notices(self.store, self.logical_session_id)
            .await?;
        write_opening_notices(&reopened);
        self.context.current_harness = harness_id;
        if let Some(mode) = self.session.mode_in_effect() {
            match reopened.set_mode_or_manual_fallback(mode).await {
                Ok(_) => {
                    let policy = reopened.decision_policy().min(self.broker.policy().await);
                    self.broker.set_policy(policy).await;
                }
                Err(error) => {
                    reopened.shutdown().await;
                    return Err(error);
                }
            }
        }
        std::mem::replace(self.session, reopened).shutdown().await;
        std::mem::take(&mut self.orch_session).shutdown().await;
        self.harness_lost = false;
        Ok(())
    }

    async fn reopened_for_command(&mut self) -> bool {
        match Box::pin(self.reopen_if_lost()).await {
            Ok(()) => true,
            Err(error) => {
                write_stderr_line(t!(cli::PLAIN_RECOVERY_FAILED, error = format!("{error:#}")));
                false
            }
        }
    }

    async fn finish_switch(&mut self, previous_harness: &str) {
        if self.context.current_harness != previous_harness {
            self.harness_lost = false;
            std::mem::take(&mut self.orch_session).shutdown().await;
        }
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
        self.finish_switch(&previous_harness).await;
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
        self.finish_switch(&previous_harness).await;
    }

    async fn handle_line(&mut self, line: String) {
        if line.trim().is_empty() {
            return;
        }
        if slash_command_argument(&line, "/switch").is_some() {
            self.switch_harness(&line).await;
        } else if let Some(argument) = slash_command_argument(&line, "/model") {
            self.change_model(argument).await;
        } else if let Some(argument) = slash_command_argument(&line, "/effort") {
            self.change_effort(argument).await;
        } else if let Some(argument) = slash_command_argument(&line, "/detail") {
            handle_detail_command(self.context, argument);
        } else if let Some(argument) = slash_command_argument(&line, "/export") {
            handle_export_command(
                self.store,
                self.logical_session_id,
                &self.context.local_cwd,
                argument,
            )
            .await;
        } else if line == "/login" {
            handle_login_command(self.store, self.context).await;
        } else if let Some(command) = parse_research_command(&line) {
            queue_research(self.store, self.logical_session_id, &self.queue, command).await;
        } else if !is_swarm_command(&line) && harness_lacks_command(&line, self.session.controls())
        {
            write_stderr_line(t!(cli::PLAIN_UNKNOWN_SLASH_HINT));
        } else {
            submit_interactive(&self.queue, line).await;
        }
    }

    async fn change_model(&mut self, argument: &str) {
        if !self.reopened_for_command().await {
            return;
        }
        let (tier, rest) = split_tier_prefix(argument);
        if let Some(tier) = tier {
            handle_tier_model_command(self.store, self.context, tier, rest).await;
        } else {
            handle_model_command(self.session, self.store, self.context, argument).await;
        }
    }

    async fn change_effort(&mut self, argument: &str) {
        if !self.reopened_for_command().await {
            return;
        }
        let (tier, rest) = split_tier_prefix(argument);
        if let Some(tier) = tier {
            handle_tier_effort_command(self.store, self.context, tier, rest).await;
        } else {
            handle_effort_command(self.session, self.store, self.logical_session_id, argument)
                .await;
        }
    }
}
