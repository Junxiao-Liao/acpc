use std::path::{Path, PathBuf};

use acpc_core::approvals::{BrokerCard, DecisionBroker};
use acpc_core::{ActiveOrchestration, LiveSession, LocalEventStore, TierMode};
use acpc_protocol::events::SessionEvent;
use acpc_protocol::history::HistoryPage;
use acpc_protocol::orchestration::Tier;
use acpc_protocol::remote_work::BridgeClientMessage;
use tokio::sync::{broadcast, mpsc};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::launch_session::{self, LaunchInput};
use crate::remote_bridge::{error_payload, reply_bridge};
use crate::tui_app::form_state::FormState;
use crate::tui_app::input::FusionApply;
use crate::tui_app::overlay_state::{ModelPickerState, ModelPickerTarget, Overlay};
use crate::tui_app::state::TuiState;
use crate::tui_app::text_input::TextInput;

pub struct ActiveSession {
    pub live: LiveSession,
    pub logical_session_id: Uuid,
    pub decision_events: Option<broadcast::Receiver<SessionEvent>>,
}

impl ActiveSession {
    pub async fn shutdown(self) {
        self.live.stop().await;
    }
}

pub struct StartedOutcome {
    pub launched: launch_session::LaunchedSession,
    pub history: Result<HistoryPage, String>,
}

pub enum SessionBgResult {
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

pub struct StartSessionRequest {
    pub op_id: u64,
    pub local_cwd: PathBuf,
    pub harness_id: Option<String>,
    pub model_id: Option<String>,
    pub import_native: Option<String>,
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

pub fn spawn_start_session(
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
        import_native,
        orchestration,
        notice,
        initial_prompt,
    } = req;
    tokio::spawn(async move {
        let outcome = if cancel.is_cancelled() {
            Err("Connection cancelled.".to_owned())
        } else {
            started_outcome(
                store.clone(),
                start_new_session_raw(
                    &store,
                    &local_cwd,
                    harness_id.as_deref(),
                    model_id.as_deref(),
                    import_native.as_deref(),
                    orchestration,
                )
                .await,
            )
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

#[allow(clippy::too_many_arguments)]
pub fn spawn_resume_session(
    op_id: u64,
    store: LocalEventStore,
    logical_session_id: Uuid,
    model_override: Option<String>,
    orchestration: Option<ActiveOrchestration>,
    initial_prompt: Option<String>,
    cancel: CancellationToken,
    tx: mpsc::UnboundedSender<SessionBgResult>,
) {
    tokio::spawn(async move {
        let short = logical_session_id.to_string()[..8].to_owned();
        let outcome = if cancel.is_cancelled() {
            Err("Resume cancelled.".to_owned())
        } else {
            started_outcome(
                store.clone(),
                resume_existing_raw(
                    &store,
                    logical_session_id,
                    model_override.as_deref(),
                    orchestration,
                )
                .await,
            )
            .await
        };
        let _ = tx.send(SessionBgResult::Started {
            op_id,
            outcome,
            notice: format!("Resumed session #{short}."),
            initial_prompt,
        });
    });
}

#[allow(clippy::too_many_arguments)]
pub fn spawn_fork_session(
    op_id: u64,
    store: LocalEventStore,
    source_session_id: Uuid,
    up_to_seq: Option<i64>,
    local_cwd: PathBuf,
    orchestration: Option<ActiveOrchestration>,
    initial_prompt: Option<String>,
    cancel: CancellationToken,
    tx: mpsc::UnboundedSender<SessionBgResult>,
) {
    tokio::spawn(async move {
        let outcome: Result<(Box<StartedOutcome>, String), String> = if cancel.is_cancelled() {
            Err("Fork cancelled.".to_owned())
        } else {
            let result: anyhow::Result<(Uuid, launch_session::LaunchedSession)> = async {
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
                let launched = launch_session::fork_launch(
                    launch_session::LaunchInput {
                        registry: &registry,
                        store: &store,
                        cwd: Some(local_cwd.as_path()),
                        harness_id: source_harness.as_deref(),
                        model_id: None,
                        import_native: None,
                        resume: None,
                        forms: true,
                        orchestration: orchestration.as_ref(),
                    },
                    fork_id,
                    Some(prefix),
                )
                .await?;
                anyhow::Ok((fork_id, launched))
            }
            .await;
            match result {
                Ok((fork_id, launched)) => {
                    let short = fork_id.to_string()[..8].to_owned();
                    let outcome = started_outcome(store.clone(), Ok(launched)).await;
                    outcome.map(|boxed| (boxed, format!("Forked into session #{short}.")))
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

pub struct SwitchHarnessRequest {
    pub op_id: u64,
    pub live: LiveSession,
    pub local_cwd: PathBuf,
    pub target: String,
    pub post_model: Option<String>,
    pub bridge_reply: Option<(mpsc::Sender<BridgeClientMessage>, Uuid)>,
}

pub fn spawn_switch_harness(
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
        let outcome = if cancel.is_cancelled() {
            (Err("Switch cancelled.".to_owned()), None)
        } else {
            let result = async {
                let registry = std::sync::Arc::new(store.load_registry().await?);
                live.switch_local_harness(registry, local_cwd, target.clone())
                    .await?;
                let mut post_model_outcome = None;
                if let Some(model_id) = post_model {
                    post_model_outcome =
                        Some(live.set_model(model_id).await.map_err(|e| e.to_string()));
                }
                anyhow::Ok(post_model_outcome)
            }
            .await;
            match result {
                Ok(post_model_outcome) => (Ok(()), post_model_outcome),
                Err(error) => (Err(error.to_string()), None),
            }
        };
        let (outcome, post_model_outcome) = outcome;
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

pub async fn start_new_session_raw(
    store: &LocalEventStore,
    local_cwd: &Path,
    harness_id: Option<&str>,
    model_id: Option<&str>,
    import_native: Option<&str>,
    orchestration_override: Option<ActiveOrchestration>,
) -> anyhow::Result<launch_session::LaunchedSession> {
    let registry = store.load_registry().await?;
    let settings = store.load_settings().await?;
    let chosen_harness = harness_id
        .or_else(|| settings.effective_lead(&registry))
        .ok_or_else(|| anyhow::anyhow!("no harness configured"))?;
    let chosen_model = model_id.or_else(|| {
        if settings.lead_harness.as_deref() == Some(chosen_harness) {
            settings.lead_model.as_deref()
        } else {
            None
        }
    });
    let orchestration = orchestration_override;
    launch_session::start(LaunchInput {
        registry: &registry,
        store,
        cwd: Some(local_cwd),
        harness_id: Some(chosen_harness),
        model_id: chosen_model,
        import_native,
        resume: None,
        forms: true,
        orchestration: orchestration.as_ref(),
    })
    .await
}

pub async fn resume_existing_raw(
    store: &LocalEventStore,
    logical_session_id: Uuid,
    model_override: Option<&str>,
    orchestration_override: Option<ActiveOrchestration>,
) -> anyhow::Result<launch_session::LaunchedSession> {
    let registry = store.load_registry().await?;
    let orchestration = orchestration_override;
    launch_session::start(LaunchInput {
        registry: &registry,
        store,
        cwd: None,
        harness_id: None,
        model_id: model_override,
        import_native: None,
        resume: Some(logical_session_id),
        forms: true,
        orchestration: orchestration.as_ref(),
    })
    .await
}

pub async fn finalize_active(
    started: StartedOutcome,
    store: &LocalEventStore,
    state: &mut TuiState,
) -> ActiveSession {
    let StartedOutcome { launched, history } = started;
    let orchestration = launched.orchestration.clone();
    let logical_session_id = launched.logical_session_id;
    let controls = launched.session.controls().clone();
    state.local_cwd = launched.local_cwd.clone();
    state.reset_for_session(logical_session_id, launched.harness_id, controls);
    match history {
        Ok(page) => crate::tui_app::history_view::apply_latest_page(state, page),
        Err(error) => state.notice = format!("History load failed: {error}"),
    }
    state.session_connected = true;
    let live = LiveSession::start_local_with_launch_policy(
        launched.session,
        store.clone(),
        logical_session_id,
        launched.session_lease,
        launched.local_cwd.clone(),
        orchestration.clone(),
    );
    live.set_orchestration_override(orchestration).await;
    if !state.approval_mode.trim().is_empty() {
        live.initialize_mode(state.approval_mode.clone()).await;
    }
    let decision_events = live.broker().subscribe();
    ActiveSession {
        live,
        logical_session_id,
        decision_events: Some(decision_events),
    }
}

pub fn build_active_model_picker(
    state: &TuiState,
    initial_query: String,
) -> (ModelPickerState, bool) {
    let mut models = state.controls.models.clone();
    let mut needs_load = false;
    if models.is_empty() && !state.harness.is_empty() {
        if let Some(cached) = state
            .cached_setup
            .as_ref()
            .and_then(|snap| snap.harness_models.get(&state.harness))
        {
            models = cached.clone();
        } else {
            needs_load = true;
        }
    }
    let fallback_effort_options = state
        .cached_setup
        .as_ref()
        .and_then(|snapshot| snapshot.harness_effort_options.get(&state.harness))
        .cloned()
        .unwrap_or_default();
    let mut model_effort_options = state
        .cached_setup
        .as_ref()
        .and_then(|snapshot| snapshot.harness_model_effort_options.get(&state.harness))
        .cloned()
        .unwrap_or_default();
    let mut model_efforts = state
        .cached_setup
        .as_ref()
        .and_then(|snapshot| snapshot.harness_model_efforts.get(&state.harness))
        .cloned()
        .unwrap_or_default();
    let live_effort_options = state
        .controls
        .thought_level_option()
        .and_then(|option| {
            option
                .select_options()
                .map(<[acpc_protocol::capabilities::SessionConfigChoice]>::to_vec)
        })
        .unwrap_or_default();
    if let Some(model_id) = state.controls.current_model.clone() {
        model_effort_options.insert(model_id.clone(), live_effort_options.clone());
        if let Some(effort) = state
            .controls
            .thought_level_option()
            .and_then(|option| option.current_value_str().map(str::to_owned))
        {
            model_efforts.insert(model_id, effort);
        }
    }
    let preferred_effort = state
        .controls
        .thought_level_option()
        .and_then(|option| option.current_value_str().map(str::to_owned))
        .or_else(|| {
            state.cached_setup.as_ref().and_then(|snapshot| {
                snapshot
                    .tier_preferences
                    .get(&(Tier::Lead, state.harness.clone()))
                    .and_then(|preference| preference.effort.clone())
            })
        });
    if let (Some(model), Some(effort)) = (state.controls.current_model.clone(), preferred_effort) {
        model_efforts.insert(model, effort);
    }
    let mut picker = ModelPickerState {
        title: if state.harness.is_empty() {
            "Model".to_owned()
        } else {
            format!("Model · {}", state.harness)
        },
        harness_id: state.harness.clone(),
        models,
        current_model: state.controls.current_model.clone(),
        effort_options: live_effort_options,
        fallback_effort_options,
        model_effort_options,
        model_efforts,
        probing_model: None,
        effort_selected: 0,
        loading: needs_load,
        query: TextInput::new(initial_query),
        selected: 0,
        scroll: 0,
        allow_save_default: !state.harness.is_empty(),
        target: ModelPickerTarget::ActiveSession,
        return_to_setup: None,
    };
    picker.sync_effort_to_highlighted();
    (picker, needs_load)
}

pub fn orchestration_from_apply(apply: &FusionApply) -> Option<ActiveOrchestration> {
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

pub async fn open_pending_form(active: Option<&ActiveSession>, state: &mut TuiState) {
    open_pending_form_from_broker(active.map(|active| active.live.broker()), state).await;
}

pub async fn open_pending_form_from_broker(broker: Option<&DecisionBroker>, state: &mut TuiState) {
    let Some(first) = state.pending_forms.first() else {
        return;
    };
    state.form_minimized = false;
    if let Some(broker) = broker {
        let cards = broker.cards().await;
        if let Some(BrokerCard::Form(view)) = cards
            .into_iter()
            .find(|card| card.decision_id() == first.decision_id)
        {
            state.overlay = Some(Overlay::Form(FormState::from_view(&view)));
        }
        return;
    }
    state.overlay = Some(Overlay::Form(FormState::from_card(first)));
}
