use std::path::{Path, PathBuf};

use acpc_core::approvals::DecisionBroker;
use acpc_core::diagnostics::redact_secrets;
use acpc_core::{DEFAULT_MODEL_EFFORT_KEY, LocalEventStore, TierCandidate};
use acpc_protocol::approval_mode::match_requested_mode;
use acpc_protocol::approvals::PermissionDecision;
use acpc_protocol::capabilities::SessionControls;
use acpc_protocol::elicitation::FormDecision;
use acpc_protocol::orchestration::{ResearchRequest, Tier};
use acpc_protocol::remote_work::{BridgeClientMessage, BridgeServerMessage};
use anyhow::anyhow;
use rust_i18n::t;
use serde_json::{Value, json};
use tokio::sync::mpsc;
use uuid::Uuid;

use crate::plain::commands::with_saved_values;
use crate::remote_bridge::{BridgeCommand, error_payload, reply_bridge, workspace_files_payload};
use crate::strings::bridge;

pub(crate) enum BridgeAction {
    SubmitPrompt {
        text: String,
        research: Option<ResearchRequest>,
    },
    CancelTurn {
        turn_id: Uuid,
    },
    ResolvePermission {
        decision_id: Uuid,
        decision: PermissionDecision,
    },
    ResolveForm {
        decision_id: Uuid,
        decision: FormDecision,
    },
    GetForm {
        decision_id: Uuid,
    },
    SwitchHarness {
        harness: String,
    },
    SetSessionModel {
        model_id: String,
    },
    SetTierModel {
        tier: Tier,
        model_id: String,
    },
    SetSessionThoughtLevel {
        thought_level: String,
    },
    SetTierThoughtLevel {
        tier: Tier,
        thought_level: String,
    },
    SetMode {
        mode_id: String,
    },
    SearchFiles {
        query: String,
        limit: usize,
    },
    Boards(BoardRequest),
    Refuse {
        reason: String,
    },
}

pub(crate) enum BoardRequest {
    List,
    Read {
        board: String,
        after: u64,
    },
    Post {
        board: String,
        text: String,
        to: Vec<String>,
    },
}

pub(crate) struct BridgeReplyChannel {
    pub sender: mpsc::Sender<BridgeClientMessage>,
    pub request_id: Uuid,
}

impl BridgeReplyChannel {
    pub(crate) async fn send(&self, response: BridgeResponse) {
        if let Some(controls) = response.controls {
            let _ = self
                .sender
                .send(BridgeClientMessage::Controls { controls })
                .await;
        }
        reply_bridge(&self.sender, self.request_id, response.ok, response.payload).await;
    }
}

pub(crate) struct BridgeResponse {
    pub controls: Option<SessionControls>,
    pub ok: bool,
    pub payload: Value,
}

impl BridgeResponse {
    fn accepted(payload: Value) -> Self {
        Self {
            controls: None,
            ok: true,
            payload,
        }
    }

    pub(crate) fn accepted_with_controls(payload: Value, controls: SessionControls) -> Self {
        Self {
            controls: Some(controls),
            ok: true,
            payload,
        }
    }

    pub(crate) fn rejected(message: &str) -> Self {
        Self {
            controls: None,
            ok: false,
            payload: error_payload(message),
        }
    }

    pub(crate) fn failed(error: &anyhow::Error) -> Self {
        Self::rejected(&redact_secrets(&format!("{error:#}")))
    }

    fn from_result(result: anyhow::Result<Value>) -> Self {
        match result {
            Ok(payload) => Self::accepted(payload),
            Err(error) => Self::failed(&error),
        }
    }
}

pub(crate) trait BridgeFrontEnd {
    fn store(&self) -> &LocalEventStore;
    fn broker(&self) -> &DecisionBroker;
    fn workspace_root(&self) -> &Path;
    async fn controls(&self) -> SessionControls;
    fn sole_candidate(&self, tier: Tier) -> anyhow::Result<Option<TierCandidate>>;
    async fn adopt_candidate(&mut self, tier: Tier, candidate: TierCandidate);
    async fn submit_prompt(
        &mut self,
        text: String,
        research: Option<ResearchRequest>,
    ) -> anyhow::Result<Uuid>;
    async fn board_request(&self, _request: BoardRequest) -> anyhow::Result<Value> {
        Err(anyhow!(t!(bridge::ERROR_NO_BOARDS).into_owned()))
    }
    async fn cancel_turn(&mut self, turn_id: Uuid) -> anyhow::Result<bool>;
    async fn switch_harness(&mut self, harness: String, reply: BridgeReplyChannel);
    async fn set_model(&mut self, model_id: &str) -> anyhow::Result<SessionControls>;
    async fn set_thought_level(&mut self, thought_level: &str) -> anyhow::Result<SessionControls>;
    async fn set_native_mode(&mut self, mode_id: &str) -> anyhow::Result<String>;
}

pub(crate) fn parse_bridge_request(message: BridgeServerMessage) -> Option<(Uuid, BridgeAction)> {
    match message {
        BridgeServerMessage::SubmitPrompt {
            request_id,
            text,
            research,
        } => Some((request_id, BridgeAction::SubmitPrompt { text, research })),
        BridgeServerMessage::CancelTurn {
            request_id,
            turn_id,
        } => Some((request_id, BridgeAction::CancelTurn { turn_id })),
        BridgeServerMessage::ResolvePermission {
            request_id,
            decision_id,
            decision,
        } => Some((
            request_id,
            BridgeAction::ResolvePermission {
                decision_id,
                decision,
            },
        )),
        BridgeServerMessage::ResolveForm {
            request_id,
            decision_id,
            decision,
        } => Some((
            request_id,
            BridgeAction::ResolveForm {
                decision_id,
                decision,
            },
        )),
        BridgeServerMessage::GetForm {
            request_id,
            decision_id,
        } => Some((request_id, BridgeAction::GetForm { decision_id })),
        BridgeServerMessage::SwitchHarness {
            request_id,
            harness,
        } => Some((
            request_id,
            BridgeAction::SwitchHarness {
                harness: harness.trim().to_owned(),
            },
        )),
        BridgeServerMessage::SetModel {
            request_id,
            model_id,
            tier,
        } => Some((request_id, model_action(tier.as_deref(), model_id))),
        BridgeServerMessage::SetThoughtLevel {
            request_id,
            thought_level,
            tier,
        } => Some((
            request_id,
            thought_level_action(tier.as_deref(), thought_level),
        )),
        BridgeServerMessage::SetMode {
            request_id,
            mode_id,
        } => Some((request_id, BridgeAction::SetMode { mode_id })),
        BridgeServerMessage::SearchFiles {
            request_id,
            q,
            limit,
        } => Some((request_id, BridgeAction::SearchFiles { query: q, limit })),
        BridgeServerMessage::ListBoards { request_id } => {
            Some((request_id, BridgeAction::Boards(BoardRequest::List)))
        }
        BridgeServerMessage::ReadBoard {
            request_id,
            board,
            after,
        } => Some((
            request_id,
            BridgeAction::Boards(BoardRequest::Read { board, after }),
        )),
        BridgeServerMessage::PostToBoard {
            request_id,
            board,
            text,
            to,
        } => Some((
            request_id,
            BridgeAction::Boards(BoardRequest::Post { board, text, to }),
        )),
        BridgeServerMessage::Registered { .. } | BridgeServerMessage::Close => None,
    }
}

fn model_action(tier: Option<&str>, model_id: String) -> BridgeAction {
    match tier.map(Tier::parse) {
        None | Some(Some(Tier::Lead)) => BridgeAction::SetSessionModel { model_id },
        Some(Some(tier)) => BridgeAction::SetTierModel { tier, model_id },
        Some(None) => unknown_tier(),
    }
}

fn thought_level_action(tier: Option<&str>, thought_level: String) -> BridgeAction {
    match tier.map(Tier::parse) {
        None | Some(Some(Tier::Lead)) => BridgeAction::SetSessionThoughtLevel { thought_level },
        Some(Some(tier)) => BridgeAction::SetTierThoughtLevel {
            tier,
            thought_level,
        },
        Some(None) => unknown_tier(),
    }
}

fn unknown_tier() -> BridgeAction {
    BridgeAction::Refuse {
        reason: t!(bridge::ERROR_UNKNOWN_TIER).into_owned(),
    }
}

pub(crate) async fn handle_bridge_command<F: BridgeFrontEnd>(
    command: BridgeCommand,
    front_end: &mut F,
) {
    let BridgeCommand { action, reply } = command;
    let response = match action {
        BridgeAction::SubmitPrompt { text, research } => {
            let submitted = front_end.submit_prompt(text, research).await;
            BridgeResponse::from_result(submitted.map(|turn_id| json!({"turn_id": turn_id})))
        }
        BridgeAction::CancelTurn { turn_id } => cancel_turn(front_end, turn_id).await,
        BridgeAction::ResolvePermission {
            decision_id,
            decision,
        } => resolve_permission(front_end.broker(), decision_id, decision).await,
        BridgeAction::ResolveForm {
            decision_id,
            decision,
        } => resolve_form(front_end.broker(), decision_id, decision).await,
        BridgeAction::GetForm { decision_id } => get_form(front_end.broker(), decision_id).await,
        BridgeAction::SwitchHarness { harness } => {
            front_end.switch_harness(harness, reply).await;
            return;
        }
        BridgeAction::SetSessionModel { model_id } => set_session_model(front_end, &model_id).await,
        BridgeAction::SetTierModel { tier, model_id } => {
            BridgeResponse::from_result(set_tier_model(front_end, tier, &model_id).await)
        }
        BridgeAction::SetSessionThoughtLevel { thought_level } => {
            set_session_thought_level(front_end, &thought_level).await
        }
        BridgeAction::SetTierThoughtLevel {
            tier,
            thought_level,
        } => BridgeResponse::from_result(
            set_tier_thought_level(front_end, tier, &thought_level).await,
        ),
        BridgeAction::SetMode { mode_id } => set_mode(front_end, &mode_id).await,
        BridgeAction::SearchFiles { query, limit } => {
            let root = front_end.workspace_root().to_path_buf();
            tokio::spawn(search_files(root, query, limit, reply));
            return;
        }
        BridgeAction::Boards(request) => {
            BridgeResponse::from_result(front_end.board_request(request).await)
        }
        BridgeAction::Refuse { reason } => BridgeResponse::rejected(&reason),
    };
    reply.send(response).await;
}

async fn cancel_turn<F: BridgeFrontEnd>(front_end: &mut F, turn_id: Uuid) -> BridgeResponse {
    let requested = front_end.cancel_turn(turn_id).await.unwrap_or(false);
    BridgeResponse::accepted(json!({"requested": requested}))
}

async fn resolve_permission(
    broker: &DecisionBroker,
    decision_id: Uuid,
    decision: PermissionDecision,
) -> BridgeResponse {
    let resolved = broker.resolve(decision_id, decision).await;
    BridgeResponse::from_result(resolved.map(|status| json!({"status": status})))
}

async fn resolve_form(
    broker: &DecisionBroker,
    decision_id: Uuid,
    decision: FormDecision,
) -> BridgeResponse {
    let resolved = broker.resolve_form(decision_id, decision).await;
    BridgeResponse::from_result(resolved.map(|status| json!({"status": status})))
}

async fn get_form(broker: &DecisionBroker, decision_id: Uuid) -> BridgeResponse {
    match broker.form(decision_id).await {
        Some(form) => BridgeResponse::accepted(json!(form)),
        None => BridgeResponse::rejected(&t!(bridge::ERROR_FORM_UNAVAILABLE)),
    }
}

async fn set_session_model<F: BridgeFrontEnd>(front_end: &mut F, model_id: &str) -> BridgeResponse {
    match front_end.set_model(model_id).await {
        Ok(controls) => {
            BridgeResponse::accepted_with_controls(json!({"model": model_id}), controls)
        }
        Err(error) => BridgeResponse::failed(&error),
    }
}

fn addressed_candidate<F: BridgeFrontEnd>(
    front_end: &F,
    tier: Tier,
) -> anyhow::Result<TierCandidate> {
    front_end
        .sole_candidate(tier)?
        .ok_or_else(|| anyhow!(t!(bridge::ERROR_TIER_NOT_ACTIVE).into_owned()))
}

async fn set_tier_model<F: BridgeFrontEnd>(
    front_end: &mut F,
    tier: Tier,
    model_id: &str,
) -> anyhow::Result<Value> {
    let candidate = addressed_candidate(front_end, tier)?;
    let harness_id = candidate.harness_id.clone();
    let saved = front_end
        .store()
        .set_tier_preferences(tier, &harness_id, Some(model_id.trim()), None, None)
        .await?;
    let answer = json!({
        "tier": tier.as_str(),
        "harness_id": harness_id,
        "model_id": saved.model_id,
        "effort": saved.effort,
        "revision": saved.revision,
        "applied": "next-assignment",
    });
    front_end
        .adopt_candidate(tier, with_saved_values(candidate, saved))
        .await;
    Ok(answer)
}

async fn set_session_thought_level<F: BridgeFrontEnd>(
    front_end: &mut F,
    thought_level: &str,
) -> BridgeResponse {
    match front_end.set_thought_level(thought_level).await {
        Ok(controls) => BridgeResponse::accepted_with_controls(
            json!({"thought_level": thought_level}),
            controls,
        ),
        Err(error) => BridgeResponse::failed(&error),
    }
}

async fn set_tier_thought_level<F: BridgeFrontEnd>(
    front_end: &mut F,
    tier: Tier,
    thought_level: &str,
) -> anyhow::Result<Value> {
    let candidate = addressed_candidate(front_end, tier)?;
    let harness_id = candidate.harness_id.clone();
    let store = front_end.store();
    let saved_model_id = store
        .get_tier_preferences(tier, &harness_id)
        .await
        .ok()
        .and_then(|values| values.model_id);
    let model_id = candidate.model_id.clone().or(saved_model_id);
    let effort = thought_level.trim().to_owned();
    let effort_model_id = model_id.as_deref().unwrap_or(DEFAULT_MODEL_EFFORT_KEY);
    store
        .set_tier_model_effort(tier, &harness_id, effort_model_id, &effort)
        .await?;
    front_end
        .adopt_candidate(tier, candidate.with_effort(Some(effort.clone())))
        .await;
    Ok(json!({
        "tier": tier.as_str(),
        "harness_id": harness_id,
        "model_id": model_id,
        "effort": effort,
        "applied": "next-assignment",
    }))
}

async fn set_mode<F: BridgeFrontEnd>(front_end: &mut F, mode_id: &str) -> BridgeResponse {
    let (choices, _) = front_end.controls().await.effective_mode_choices();
    let Some(resolved) = match_requested_mode(mode_id, &choices) else {
        return BridgeResponse::rejected(&t!(bridge::ERROR_UNKNOWN_MODE));
    };
    match front_end.set_native_mode(resolved).await {
        Ok(applied) => {
            let controls = front_end.controls().await;
            front_end
                .broker()
                .set_policy(controls.classify_mode(&applied))
                .await;
            let saved = save_approval_mode(front_end.store(), &applied).await;
            BridgeResponse::accepted_with_controls(
                json!({"mode_id": applied, "persisted": saved.is_ok()}),
                controls,
            )
        }
        Err(error) => BridgeResponse::failed(&error),
    }
}

async fn save_approval_mode(store: &LocalEventStore, mode_id: &str) -> anyhow::Result<()> {
    let mode_id = mode_id.to_owned();
    store
        .update_settings(|settings| {
            settings.approval_mode = mode_id;
            Ok(())
        })
        .await
        .map(|_| ())
}

async fn search_files(root: PathBuf, query: String, limit: usize, reply: BridgeReplyChannel) {
    let found = workspace_files_payload(&root, &query, limit).await;
    reply.send(BridgeResponse::accepted(found)).await;
}
