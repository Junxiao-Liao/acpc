use std::path::Path;

use acpc_core::approvals::DecisionBroker;
use acpc_core::{LocalEventStore, TierCandidate};
use acpc_protocol::capabilities::SessionControls;
use acpc_protocol::orchestration::{ResearchRequest, Tier};
use rust_i18n::t;
use serde_json::{Value, json};
use tokio::sync::mpsc;
use uuid::Uuid;

use crate::bridge::controller::{
    BoardRequest, BridgeFrontEnd, BridgeReplyChannel, handle_bridge_command,
};
use crate::remote_bridge::{BridgeCommand, BridgeRegistration, LiveBridge, start_bridge};
use crate::strings::app;
use crate::tui_app::background::PendingOpKind;
use crate::tui_app::session_ops::mode_change::ChangedMode;
use crate::tui_app::session_ops::{
    ActiveSession, SessionBgResult, SwitchHarnessRequest, SwitchRequester, spawn_switch_harness,
};
use crate::tui_app::state::TuiState;

struct FullScreenBridgeFrontEnd<'a> {
    active: &'a ActiveSession,
    store: &'a LocalEventStore,
    local_cwd: &'a Path,
    state: &'a mut TuiState,
    sess_tx: &'a mpsc::UnboundedSender<SessionBgResult>,
}

impl FullScreenBridgeFrontEnd<'_> {
    async fn refresh_controls(&mut self) -> SessionControls {
        let controls = self.active.live.controls().await;
        self.state.session.controls = controls.clone();
        controls
    }
}

impl BridgeFrontEnd for FullScreenBridgeFrontEnd<'_> {
    fn store(&self) -> &LocalEventStore {
        self.store
    }

    fn broker(&self) -> &DecisionBroker {
        self.active.live.broker()
    }

    fn workspace_root(&self) -> &Path {
        self.local_cwd
    }

    async fn controls(&self) -> SessionControls {
        self.active.live.controls().await
    }

    fn sole_candidate(&self, tier: Tier) -> anyhow::Result<Option<TierCandidate>> {
        match self.state.session.orchestration.as_ref() {
            Some(active) => Ok(active.sole_candidate(tier)?.cloned()),
            None => Ok(None),
        }
    }

    async fn adopt_candidate(&mut self, tier: Tier, candidate: TierCandidate) {
        if let Some(active) = self.state.session.orchestration.as_mut() {
            active.replace_sole_candidate(tier, candidate.clone());
        }
        self.active
            .live
            .replace_overridden_candidate(tier, candidate)
            .await;
    }

    async fn submit_prompt(
        &mut self,
        text: String,
        research: Option<ResearchRequest>,
    ) -> anyhow::Result<Uuid> {
        self.active.live.submit_prompt(text, research).await
    }

    async fn board_request(&self, request: BoardRequest) -> anyhow::Result<Value> {
        let live = &self.active.live;
        Ok(match request {
            BoardRequest::List => json!(live.boards().await?),
            BoardRequest::Read { board, after } => json!(live.read_board(&board, after).await?),
            BoardRequest::Post { board, text, to } => {
                json!(live.post_to_board(&board, text, to).await?)
            }
        })
    }

    async fn cancel_turn(&mut self, turn_id: Uuid) -> anyhow::Result<bool> {
        self.active.live.cancel(turn_id).await
    }

    async fn switch_harness(&mut self, harness: String, reply: BridgeReplyChannel) {
        let (op_id, cancel) = self.state.start_pending_op(
            PendingOpKind::SwitchingHarness,
            t!(app::OP_SWITCHING, id = harness).into_owned(),
        );
        spawn_switch_harness(
            self.store.clone(),
            SwitchHarnessRequest {
                op_id,
                live: self.active.live.clone(),
                local_cwd: self.local_cwd.to_path_buf(),
                target: harness,
                requested_by: SwitchRequester::Bridge(reply.sender, reply.request_id),
            },
            cancel,
            self.sess_tx.clone(),
        );
    }

    async fn set_model(&mut self, model_id: &str) -> anyhow::Result<SessionControls> {
        self.active.live.set_model(model_id.to_owned()).await?;
        Ok(self.refresh_controls().await)
    }

    async fn set_thought_level(&mut self, thought_level: &str) -> anyhow::Result<SessionControls> {
        self.active
            .live
            .set_thought_level(thought_level.to_owned())
            .await?;
        Ok(self.refresh_controls().await)
    }

    async fn set_native_mode(&mut self, mode_id: &str) -> anyhow::Result<String> {
        let live = &self.active.live;
        let change = live.set_mode(mode_id.to_owned()).await?;
        let mode_in_effect = live.active_mode().await;
        let mode_id = mode_in_effect.unwrap_or_else(|| mode_id.to_owned());
        self.state.session.controls = live.controls().await;
        ChangedMode::new(mode_id.clone(), change).show(self.state);
        Ok(mode_id)
    }
}

pub(crate) async fn open_bridge(
    active: &ActiveSession,
    store: &LocalEventStore,
    local_cwd: &Path,
    harness: &str,
    host_origin: String,
    bearer_token: String,
) -> anyhow::Result<LiveBridge> {
    let registration = BridgeRegistration {
        host_origin,
        bearer_token,
        logical_session_id: active.logical_session_id,
        harness: harness.to_owned(),
        cwd: local_cwd.display().to_string(),
        controls: active.live.controls().await,
        runs_swarms: true,
    };
    start_bridge(registration, store.clone())
}

pub(crate) async fn handle_idle_command(
    cmd: BridgeCommand,
    active: &mut ActiveSession,
    store: &LocalEventStore,
    local_cwd: &Path,
    state: &mut TuiState,
    sess_tx: &mpsc::UnboundedSender<SessionBgResult>,
) {
    let mut front_end = FullScreenBridgeFrontEnd {
        active,
        store,
        local_cwd,
        state,
        sess_tx,
    };
    handle_bridge_command(cmd, &mut front_end).await;
}
