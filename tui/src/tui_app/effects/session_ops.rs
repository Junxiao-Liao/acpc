use std::path::{Path, PathBuf};

use acpc_core::approvals::{BrokerCard, DecisionBroker};
use acpc_core::{ActiveOrchestration, LiveSession, LocalEventStore, TierMode};
use acpc_protocol::events::SessionEvent;
use acpc_protocol::history::HistoryPage;
use acpc_protocol::remote_work::BridgeClientMessage;
use tokio::sync::{broadcast, mpsc};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use rust_i18n::t;

use crate::launch_session::{self, LaunchInput};
use crate::remote_bridge::{error_payload, reply_bridge};
use crate::strings::app;
use crate::tui_app::form_state::FormState;
use crate::tui_app::input::FusionApply;
use crate::tui_app::overlay_state::Overlay;
use crate::tui_app::state::TuiState;

pub(crate) struct ActiveSession {
    pub live: LiveSession,
    pub logical_session_id: Uuid,
    pub decision_events: Option<broadcast::Receiver<SessionEvent>>,
}

impl ActiveSession {
    pub(crate) async fn shutdown(self) {
        self.live.stop().await;
    }
}

pub(crate) struct StartedOutcome {
    pub launched: launch_session::LaunchedSession,
    pub history: Result<HistoryPage, String>,
}

pub(crate) enum SessionBgResult {
    Started {
        op_id: u64,
        outcome: Result<Box<StartedOutcome>, String>,
        notice: String,
        initial_prompt: Option<String>,
    },
    Switched {
        op_id: u64,
        target: String,
        outcome: Result<(), String>,
        post_model_outcome: Option<Result<(), String>>,
    },
}

pub(crate) struct StartSessionRequest {
    pub op_id: u64,
    pub local_cwd: PathBuf,
    pub harness_id: Option<String>,
    pub model_id: Option<String>,
    pub orchestration: Option<ActiveOrchestration>,
    pub notice: String,
    pub initial_prompt: Option<String>,
}

async fn started_outcome(
    store: LocalEventStore,
    launched: anyhow::Result<launch_session::LaunchedSession>,
) -> Result<Box<StartedOutcome>, String> {
    let launched = launched.map_err(|error| error.to_string())?;
    let history = store
        .history_page(launched.logical_session_id, None)
        .await
        .map_err(|error| error.to_string());
    Ok(Box::new(StartedOutcome { launched, history }))
}

pub(crate) fn spawn_start_session(
    store: LocalEventStore,
    req: StartSessionRequest,
    cancel: CancellationToken,
    tx: mpsc::UnboundedSender<SessionBgResult>,
) {
    let StartSessionRequest {
        op_id,
        local_cwd,
        harness_id,
        model_id,
        orchestration,
        notice,
        initial_prompt,
    } = req;
    tokio::spawn(async move {
        let outcome = if cancel.is_cancelled() {
            Err(t!(app::CONNECTION_CANCELLED).into_owned())
        } else {
            Box::pin(started_outcome(
                store.clone(),
                start_new_session_raw(
                    &store,
                    &local_cwd,
                    harness_id.as_deref(),
                    model_id.as_deref(),
                    orchestration,
                )
                .await,
            ))
            .await
        };
        let _ = tx.send(SessionBgResult::Started {
            op_id,
            outcome,
            notice,
            initial_prompt,
        });
    });
}

pub(crate) struct ResumeSessionRequest {
    pub op_id: u64,
    pub store: LocalEventStore,
    pub logical_session_id: Uuid,
    pub model_override: Option<String>,
    pub orchestration: Option<ActiveOrchestration>,
    pub initial_prompt: Option<String>,
}

pub(crate) struct ForkSessionRequest {
    pub op_id: u64,
    pub store: LocalEventStore,
    pub source_session_id: Uuid,
    pub up_to_seq: Option<i64>,
    pub local_cwd: PathBuf,
    pub orchestration: Option<ActiveOrchestration>,
    pub initial_prompt: Option<String>,
}

pub(crate) fn spawn_resume_session(
    req: ResumeSessionRequest,
    cancel: CancellationToken,
    tx: mpsc::UnboundedSender<SessionBgResult>,
) {
    let ResumeSessionRequest {
        op_id,
        store,
        logical_session_id,
        model_override,
        orchestration,
        initial_prompt,
    } = req;
    tokio::spawn(async move {
        let short = logical_session_id.to_string()[..8].to_owned();
        let outcome = if cancel.is_cancelled() {
            Err(t!(app::RESUME_CANCELLED).into_owned())
        } else {
            Box::pin(started_outcome(
                store.clone(),
                resume_existing_raw(
                    &store,
                    logical_session_id,
                    model_override.as_deref(),
                    orchestration,
                )
                .await,
            ))
            .await
        };
        let _ = tx.send(SessionBgResult::Started {
            op_id,
            outcome,
            notice: t!(app::RESUMED_NOTICE, short = short).into_owned(),
            initial_prompt,
        });
    });
}

pub(crate) fn spawn_fork_session(
    req: ForkSessionRequest,
    cancel: CancellationToken,
    tx: mpsc::UnboundedSender<SessionBgResult>,
) {
    let ForkSessionRequest {
        op_id,
        store,
        source_session_id,
        up_to_seq,
        local_cwd,
        orchestration,
        initial_prompt,
    } = req;
    tokio::spawn(async move {
        let outcome: Result<(Box<StartedOutcome>, String), String> = if cancel.is_cancelled() {
            Err(t!(app::FORK_CANCELLED).into_owned())
        } else {
            let result: anyhow::Result<(Uuid, launch_session::LaunchedSession)> = Box::pin(async {
                let head = match up_to_seq {
                    Some(seq) => seq,
                    None => store.head(source_session_id).await?,
                };
                let cwd_text = local_cwd.to_string_lossy().to_string();
                let fork_id = acpc_core::local_events::lineage::fork_session_events(
                    &store,
                    source_session_id,
                    head,
                    &cwd_text,
                )
                .await?;
                let prefix = acpc_core::local_events::lineage::compile_verbatim_prefix(
                    &store,
                    source_session_id,
                    head,
                    acpc_core::local_events::lineage::DEFAULT_PREFIX_BUDGET_CHARS,
                )
                .await?;
                let registry = store.load_registry().await?;
                let source_harness = store
                    .latest_binding(source_session_id)
                    .await
                    .map(|binding| binding.harness_id)
                    .ok();
                let launched = Box::pin(launch_session::fork_launch(
                    launch_session::LaunchInput {
                        registry: &registry,
                        store: &store,
                        cwd: Some(local_cwd.as_path()),
                        harness_id: source_harness.as_deref(),
                        model_id: None,
                        resume: None,
                        forms: true,
                        orchestration: orchestration.as_ref(),
                    },
                    fork_id,
                    Some(prefix),
                ))
                .await?;
                anyhow::Ok((fork_id, launched))
            })
            .await;
            match result {
                Ok((fork_id, launched)) => {
                    let short = fork_id.to_string()[..8].to_owned();
                    let outcome = Box::pin(started_outcome(store.clone(), Ok(launched))).await;
                    outcome.map(|boxed| (boxed, t!(app::FORKED_NOTICE, short = short).into_owned()))
                }
                Err(error) => Err(error.to_string()),
            }
        };
        let (outcome, notice) = match outcome {
            Ok((boxed, notice)) => (Ok(boxed), notice),
            Err(error) => (Err(error), String::new()),
        };
        let _ = tx.send(SessionBgResult::Started {
            op_id,
            outcome,
            notice,
            initial_prompt,
        });
    });
}

pub(crate) struct SwitchHarnessRequest {
    pub op_id: u64,
    pub live: LiveSession,
    pub local_cwd: PathBuf,
    pub target: String,
    pub post_model: Option<String>,
    pub bridge_reply: Option<(mpsc::Sender<BridgeClientMessage>, Uuid)>,
}

pub(crate) async fn switch_live_harness(
    store: &LocalEventStore,
    live: &LiveSession,
    local_cwd: PathBuf,
    target: &str,
    cancel: &CancellationToken,
) -> anyhow::Result<()> {
    let registry = std::sync::Arc::new(store.load_registry().await?);
    let switch = live.switch_local_harness(registry, local_cwd, target.to_owned());
    cancel
        .run_until_cancelled(switch)
        .await
        .ok_or_else(|| anyhow::anyhow!(t!(app::SWITCH_CANCELLED).into_owned()))?
}

pub(crate) fn spawn_switch_harness(
    store: LocalEventStore,
    req: SwitchHarnessRequest,
    cancel: CancellationToken,
    tx: mpsc::UnboundedSender<SessionBgResult>,
) {
    let SwitchHarnessRequest {
        op_id,
        live,
        local_cwd,
        target,
        post_model,
        bridge_reply,
    } = req;
    tokio::spawn(async move {
        let result = async {
            switch_live_harness(&store, &live, local_cwd, &target, &cancel).await?;
            let mut post_model_outcome = None;
            if let Some(model_id) = post_model {
                post_model_outcome =
                    Some(live.set_model(model_id).await.map_err(|e| e.to_string()));
            }
            anyhow::Ok(post_model_outcome)
        }
        .await;
        let (outcome, post_model_outcome) = match result {
            Ok(post_model_outcome) => (Ok(()), post_model_outcome),
            Err(error) => (Err(error.to_string()), None),
        };
        if let Some((reply, request_id)) = bridge_reply {
            if outcome.is_ok() {
                let _ = reply
                    .send(BridgeClientMessage::Controls {
                        controls: live.controls().await,
                    })
                    .await;
            }
            let (ok, payload) = match &outcome {
                Ok(()) => (true, serde_json::json!({"harness": target})),
                Err(error) => (false, error_payload(error)),
            };
            reply_bridge(&reply, request_id, ok, payload).await;
        }
        let _ = tx.send(SessionBgResult::Switched {
            op_id,
            target,
            outcome,
            post_model_outcome,
        });
    });
}

pub(crate) async fn start_new_session_raw(
    store: &LocalEventStore,
    local_cwd: &Path,
    harness_id: Option<&str>,
    model_id: Option<&str>,
    orchestration_override: Option<ActiveOrchestration>,
) -> anyhow::Result<launch_session::LaunchedSession> {
    let registry = store.load_registry().await?;
    let settings = store.load_settings().await?;
    let chosen_harness = harness_id
        .or_else(|| settings.effective_lead(&registry))
        .ok_or_else(|| anyhow::anyhow!(t!(app::NO_HARNESS_CONFIGURED).into_owned()))?;
    let chosen_model = model_id.or_else(|| {
        if settings.lead_harness.as_deref() == Some(chosen_harness) {
            settings.lead_model.as_deref()
        } else {
            None
        }
    });
    let orchestration = orchestration_override;
    Box::pin(launch_session::start(LaunchInput {
        registry: &registry,
        store,
        cwd: Some(local_cwd),
        harness_id: Some(chosen_harness),
        model_id: chosen_model,
        resume: None,
        forms: true,
        orchestration: orchestration.as_ref(),
    }))
    .await
}

pub(crate) async fn resume_existing_raw(
    store: &LocalEventStore,
    logical_session_id: Uuid,
    model_override: Option<&str>,
    orchestration_override: Option<ActiveOrchestration>,
) -> anyhow::Result<launch_session::LaunchedSession> {
    let registry = store.load_registry().await?;
    let orchestration = orchestration_override;
    Box::pin(launch_session::start(LaunchInput {
        registry: &registry,
        store,
        cwd: None,
        harness_id: None,
        model_id: model_override,
        resume: Some(logical_session_id),
        forms: true,
        orchestration: orchestration.as_ref(),
    }))
    .await
}

pub(crate) async fn finalize_active(
    started: StartedOutcome,
    store: &LocalEventStore,
    state: &mut TuiState,
) -> ActiveSession {
    let StartedOutcome { launched, history } = started;
    let orchestration = launched.orchestration.clone();
    let logical_session_id = launched.logical_session_id;
    let controls = launched.session.controls().clone();
    state.session.local_cwd = launched.local_cwd.clone();
    state.reset_for_session(logical_session_id, launched.harness_id, controls);
    match history {
        Ok(page) => crate::tui_app::history_view::apply_latest_page(state, page),
        Err(error) => {
            state.notifications.notice = t!(app::HISTORY_LOAD_FAILED, error = error).into_owned();
        }
    }
    state.session.session_connected = true;
    let live = LiveSession::start_local_with_launch_policy(
        launched.session,
        store.clone(),
        logical_session_id,
        launched.session_lease,
        launched.local_cwd.clone(),
        orchestration.clone(),
    );
    live.set_orchestration_override(orchestration).await;
    if let Some(mode) = live.active_mode().await {
        state.session.approval_mode = mode.clone();
        live.initialize_mode(mode).await;
    } else if !state.session.approval_mode.trim().is_empty() {
        live.initialize_mode(state.session.approval_mode.clone())
            .await;
    }
    let decision_events = live.broker().subscribe();
    ActiveSession {
        live,
        logical_session_id,
        decision_events: Some(decision_events),
    }
}

pub(crate) fn orchestration_from_apply(apply: &FusionApply) -> Option<ActiveOrchestration> {
    if !apply.allow_automated_workers {
        return None;
    }
    match apply.tier_mode {
        TierMode::Solo => None,
        TierMode::TwoTier => apply
            .worker_harness
            .clone()
            .map(|worker| ActiveOrchestration {
                middle: None,
                middle_model: None,
                middle_model_override: false,
                worker,
                worker_model: apply.worker_model.clone(),
                worker_model_override: false,
                delegation_policy: apply.delegation_policy,
            }),
        TierMode::ThreeTier => match (apply.worker_harness.clone(), apply.middle_harness.clone()) {
            (Some(worker), Some(middle)) => Some(ActiveOrchestration {
                middle: Some(middle),
                middle_model: apply.middle_model.clone(),
                middle_model_override: false,
                worker,
                worker_model: apply.worker_model.clone(),
                worker_model_override: false,
                delegation_policy: apply.delegation_policy,
            }),
            _ => None,
        },
    }
}

pub(crate) async fn open_pending_form(active: Option<&ActiveSession>, state: &mut TuiState) {
    open_pending_form_from_broker(active.map(|active| active.live.broker()), state).await;
}

pub(crate) async fn open_pending_form_from_broker(
    broker: Option<&DecisionBroker>,
    state: &mut TuiState,
) {
    let Some(first) = state.overlay.pending_forms.first() else {
        return;
    };
    let decision_id = first.decision_id;
    let form_from_card = FormState::from_card(first);
    state.overlay.form_minimized = false;
    if state.overlay.reveal_hidden_form(decision_id) {
        return;
    }
    if let Some(broker) = broker {
        let cards = broker.cards().await;
        if let Some(BrokerCard::Form(view)) = cards
            .into_iter()
            .find(|card| card.decision_id() == decision_id)
        {
            state.overlay.overlay = Some(Overlay::Form(FormState::from_view(&view)));
        }
        return;
    }
    state.overlay.overlay = Some(Overlay::Form(form_from_card));
}
