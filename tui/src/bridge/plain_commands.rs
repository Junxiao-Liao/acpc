use std::borrow::Cow;
use std::path::Path;

use acpc_core::approvals::DecisionBroker;
use acpc_core::handoff::{HandoffSource, SwitchContext, prepare_switch};
use acpc_core::model_effort::persist_remembered_thought_level;
use acpc_core::turn_queue::TurnQueue;
use acpc_core::{LocalEventStore, Session, TierCandidate};
use acpc_protocol::capabilities::SessionControls;
use acpc_protocol::orchestration::{ResearchRequest, Tier};
use anyhow::anyhow;
use rust_i18n::t;
use serde_json::json;
use uuid::Uuid;

use super::controller::{BridgeFrontEnd, BridgeReplyChannel, BridgeResponse};
use crate::cli::terminal_output::write_stderr_line;
use crate::plain::launch::write_opening_notices;
use crate::remote_bridge::{
    BridgeCommand, BridgeRegistration, BridgeStatus, LiveBridge, start_bridge,
};
use crate::strings::{app, bridge, cli};
use crate::terminal_session::TerminalSessionContext;

pub(crate) struct PlainBridgeFrontEnd<'a> {
    pub session: &'a mut Session,
    pub store: &'a LocalEventStore,
    pub logical_session_id: Uuid,
    pub queue: &'a TurnQueue,
    pub broker: &'a mut DecisionBroker,
    pub context: &'a mut TerminalSessionContext,
}

impl BridgeFrontEnd for PlainBridgeFrontEnd<'_> {
    fn store(&self) -> &LocalEventStore {
        self.store
    }

    fn broker(&self) -> &DecisionBroker {
        self.broker
    }

    fn workspace_root(&self) -> &Path {
        &self.context.local_cwd
    }

    async fn controls(&self) -> SessionControls {
        self.session.controls().clone()
    }

    fn sole_candidate(&self, tier: Tier) -> anyhow::Result<Option<TierCandidate>> {
        self.context.sole_candidate(tier)
    }

    async fn adopt_candidate(&mut self, tier: Tier, candidate: TierCandidate) {
        self.context.adopt_candidate(tier, candidate);
    }

    async fn submit_prompt(
        &mut self,
        text: String,
        research: Option<ResearchRequest>,
    ) -> anyhow::Result<Uuid> {
        self.queue.submit_prompt(text, research).await
    }

    async fn cancel_turn(&mut self, turn_id: Uuid) -> anyhow::Result<bool> {
        self.queue.cancel_active(turn_id).await
    }

    async fn switch_harness(&mut self, harness: String, reply: BridgeReplyChannel) {
        let switched = switch_plain_harness(
            self.session,
            self.store,
            self.logical_session_id,
            self.context,
            &harness,
            self.broker,
        )
        .await;
        let response = match switched {
            Err(error) if self.context.current_harness != harness => BridgeResponse::failed(&error),
            _ => BridgeResponse::accepted_with_controls(
                json!({"harness": harness}),
                self.session.controls().clone(),
            ),
        };
        reply.send(response).await;
    }

    async fn set_model(&mut self, model_id: &str) -> anyhow::Result<SessionControls> {
        self.session.set_model(model_id).await?;
        Ok(self.session.controls().clone())
    }

    async fn set_thought_level(&mut self, thought_level: &str) -> anyhow::Result<SessionControls> {
        self.session.set_thought_level(thought_level).await?;
        persist_remembered_thought_level(
            self.session,
            self.store,
            self.logical_session_id,
            thought_level,
        )
        .await;
        Ok(self.session.controls().clone())
    }

    async fn set_native_mode(&mut self, mode_id: &str) -> anyhow::Result<String> {
        self.session.set_mode(mode_id).await
    }
}

pub(crate) async fn open_plain_bridge(
    session: &Session,
    store: &LocalEventStore,
    logical_session_id: Uuid,
    context: &TerminalSessionContext,
) -> Option<LiveBridge> {
    let host_origin = context.bridge_host.clone()?;
    let bearer_token = context.bridge_token.clone()?;
    let registration = BridgeRegistration {
        host_origin,
        bearer_token,
        logical_session_id,
        harness: context.current_harness.clone(),
        cwd: context.local_cwd.display().to_string(),
        controls: session.controls().clone(),
        runs_swarms: false,
    };
    let mut live = match start_bridge(registration, store.clone()) {
        Ok(live) => live,
        Err(error) => {
            write_stderr_line(&t!(bridge::CONNECT_FAILED, error = error));
            return None;
        }
    };
    let outcome = live.first_outcome().await;
    write_stderr_line(bridge_status_line(&outcome));
    Some(live)
}

pub(crate) async fn recv_bridge(bridge: &mut Option<LiveBridge>) -> Option<BridgeCommand> {
    let Some(live) = bridge else {
        return std::future::pending().await;
    };
    loop {
        tokio::select! {
            biased;
            Ok(()) = live.status.changed() => {
                write_stderr_line(bridge_status_line(&live.status.borrow_and_update()));
            }
            command = live.commands.recv() => return command,
        }
    }
}

fn bridge_status_line(status: &BridgeStatus) -> Cow<'static, str> {
    match status {
        BridgeStatus::CannotConnect(reason) => t!(bridge::NOT_CONNECTED_YET, error = reason),
        _ => t!(bridge::PLAIN_STATUS, state = status.label()),
    }
}

pub(crate) async fn session_broker(
    session: &Session,
    store: &LocalEventStore,
    logical_session_id: Uuid,
) -> DecisionBroker {
    let broker = DecisionBroker::new(store.clone(), logical_session_id);
    broker.set_policy(session.decision_policy()).await;
    broker
}

pub(crate) async fn handle_switch(
    session: &mut Session,
    store: &LocalEventStore,
    logical_session_id: Uuid,
    context: &mut TerminalSessionContext,
    command: &str,
    broker: &mut DecisionBroker,
) {
    let harness = command.trim_start_matches("/switch").trim();
    let _ =
        switch_plain_harness(session, store, logical_session_id, context, harness, broker).await;
}

async fn switch_plain_harness(
    session: &mut Session,
    store: &LocalEventStore,
    logical_session_id: Uuid,
    context: &mut TerminalSessionContext,
    next: &str,
    broker: &mut DecisionBroker,
) -> anyhow::Result<()> {
    if next.is_empty() {
        return Err(tell(t!(cli::PLAIN_SWITCH_USAGE)));
    }
    if next == context.current_harness.as_str() {
        return Err(tell(t!(cli::PLAIN_SWITCH_SAME_HARNESS, harness = next)));
    }
    let registry = match store.load_registry().await {
        Ok(registry) => registry,
        Err(error) => return Err(tell_failed_switch(error)),
    };
    let prepared = Box::pin(prepare_switch(
        SwitchContext {
            store,
            logical_session_id,
            registry: &registry,
            local_cwd: &context.local_cwd,
        },
        HandoffSource {
            harness_id: context.current_harness.as_str(),
            is_local: true,
        },
        next,
        context.orchestration.clone(),
    ))
    .await;
    match prepared {
        Ok(target) => {
            let old = std::mem::replace(session, target);
            old.shutdown().await;
            next.clone_into(&mut context.current_harness);
            *broker = session_broker(session, store, logical_session_id).await;
            write_stderr_line(&t!(cli::PLAIN_HARNESS_SWITCHED, harness = next));
            write_opening_notices(session);
            Ok(())
        }
        Err(error) => Err(tell_failed_switch(error)),
    }
}

fn tell(reason: Cow<'static, str>) -> anyhow::Error {
    write_stderr_line(&reason);
    anyhow!(reason)
}

fn tell_failed_switch(error: anyhow::Error) -> anyhow::Error {
    let reason = format!("{error:#}");
    write_stderr_line(&t!(app::SWITCH_FAILED, error = reason));
    error
}
