use std::path::Path;

use acpc_core::approvals::DecisionBroker;
use acpc_core::{LocalEventStore, TierCandidate};
use acpc_protocol::capabilities::SessionControls;
use acpc_protocol::orchestration::{ResearchRequest, Tier};
use anyhow::anyhow;
use rust_i18n::t;
use uuid::Uuid;

use super::approvals::{RequestsAfterTurn, TurnInput};
use crate::bridge::controller::{BridgeFrontEnd, BridgeReplyChannel, BridgeResponse};
use crate::strings::bridge;
use crate::terminal_session::TerminalSessionContext;

pub(super) struct TurnBridgeFrontEnd<'a> {
    pub input: TurnInput<'a>,
    pub context: &'a TerminalSessionContext,
    pub requests: &'a mut RequestsAfterTurn,
}

impl BridgeFrontEnd for TurnBridgeFrontEnd<'_> {
    fn store(&self) -> &LocalEventStore {
        self.input.store
    }

    fn broker(&self) -> &DecisionBroker {
        self.input.broker
    }

    fn workspace_root(&self) -> &Path {
        &self.context.local_cwd
    }

    async fn controls(&self) -> SessionControls {
        self.input.controls.borrow().clone()
    }

    fn sole_candidate(&self, tier: Tier) -> anyhow::Result<Option<TierCandidate>> {
        match self.requests.candidates.get(&tier) {
            Some(requested) => Ok(Some(requested.clone())),
            None => self.context.sole_candidate(tier),
        }
    }

    async fn adopt_candidate(&mut self, tier: Tier, candidate: TierCandidate) {
        self.requests.candidates.insert(tier, candidate);
    }

    async fn submit_prompt(
        &mut self,
        text: String,
        research: Option<ResearchRequest>,
    ) -> anyhow::Result<Uuid> {
        self.input.queue.submit_prompt(text, research).await
    }

    async fn cancel_turn(&mut self, turn_id: Uuid) -> anyhow::Result<bool> {
        self.input.queue.cancel_active(turn_id).await
    }

    async fn switch_harness(&mut self, _harness: String, reply: BridgeReplyChannel) {
        reply
            .send(BridgeResponse::rejected(&turn_active().to_string()))
            .await;
    }

    async fn set_model(&mut self, _model_id: &str) -> anyhow::Result<SessionControls> {
        Err(turn_active())
    }

    async fn set_thought_level(&mut self, _thought_level: &str) -> anyhow::Result<SessionControls> {
        Err(turn_active())
    }

    async fn set_native_mode(&mut self, mode_id: &str) -> anyhow::Result<String> {
        self.requests.mode = Some(mode_id.to_owned());
        Ok(mode_id.to_owned())
    }
}

fn turn_active() -> anyhow::Error {
    anyhow!(t!(bridge::ERROR_TURN_ACTIVE).to_string())
}
