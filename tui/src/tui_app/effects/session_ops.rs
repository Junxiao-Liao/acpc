mod active_session;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use acpc_core::approvals::{BrokerCard, DecisionBroker};
use acpc_core::diagnostics::redact_secrets;
use acpc_core::local_events::branch::{BranchPoint, branch_page};
use acpc_core::{ActiveOrchestration, LiveSession, LocalEventStore, SettingChange};
use acpc_protocol::history::HistoryPage;
use acpc_protocol::remote_work::BridgeClientMessage;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use rust_i18n::t;

use crate::bridge::account_sign_in::SignedIn;
use crate::launch_session::{self, LaunchInput};
use crate::remote_bridge::{error_payload, reply_bridge};
use crate::strings::app;
use crate::tui_app::form_state::FormState;
use crate::tui_app::history_view::apply_latest_page;
use crate::tui_app::overlay_state::Overlay;
use crate::tui_app::side_question::SideAnswerProgress;
use crate::tui_app::state::TuiState;
pub(crate) use active_session::{
    ActiveSession, leave_session_started_for_commands, wait_until_stopped,
};

const COMMANDS_ARRIVE_WITHIN: Duration = Duration::from_secs(1);

pub(crate) type LoadedPage = Result<Arc<HistoryPage>, String>;

pub(crate) struct StartedOutcome {
    pub launched: launch_session::LaunchedSession,
    pub history: LoadedPage,
}

pub(crate) struct LaunchFailure {
    pub message: String,
    pub login_required: bool,
}

impl From<anyhow::Error> for LaunchFailure {
    fn from(error: anyhow::Error) -> Self {
        Self {
            message: format!("{error:#}"),
            login_required: acpc_core::login_required(&error),
        }
    }
}

pub(crate) enum LaunchEnd {
    Started(Box<StartedOutcome>, String),
    Failed(LaunchFailure),
    Cancelled,
}

pub(crate) struct SavedConversation {
    pub id: Uuid,
    pub harness: String,
    pub folder: PathBuf,
    pub history: LoadedPage,
}

pub(crate) enum SessionBgResult {
    BranchPage {
        branch: Uuid,
        page: LoadedPage,
    },
    SavedConversation {
        op_id: u64,
        conversation: Box<SavedConversation>,
    },
    Launch {
        op_id: u64,
        end: LaunchEnd,
    },
    Switched {
        op_id: u64,
        target: String,
        becomes_default: bool,
        outcome: Result<SettingChange, String>,
    },
    SideAnswer {
        id: Uuid,
        progress: SideAnswerProgress,
    },
    BridgeSignedIn {
        id: Uuid,
        origin: String,
        outcome: Result<SignedIn, String>,
    },
}

pub(crate) struct LaunchOp {
    pub op_id: u64,
    pub cancel: CancellationToken,
    pub stopping_session: Option<JoinHandle<()>>,
    pub store: LocalEventStore,
    pub named_tiers: Option<ActiveOrchestration>,
    pub results: mpsc::UnboundedSender<SessionBgResult>,
}

struct Launched {
    session: launch_session::LaunchedSession,
    notice: String,
    history: Option<LoadedPage>,
}

fn spawn_launch<Launch>(
    op: LaunchOp,
    launch: impl FnOnce(LocalEventStore, Option<ActiveOrchestration>) -> Launch + Send + 'static,
) where
    Launch: Future<Output = anyhow::Result<Launched>> + Send + 'static,
{
    let LaunchOp {
        op_id,
        cancel,
        stopping_session,
        store,
        named_tiers,
        results,
    } = op;
    tokio::spawn(async move {
        let launch = async {
            wait_until_stopped(stopping_session).await;
            let orchestration = match named_tiers {
                Some(named) => Some(named),
                None => store.load_settings().await?.active_orchestration(),
            };
            launch(store.clone(), orchestration).await
        };
        let launched = Box::pin(cancel.run_until_cancelled(launch)).await;
        let end = match launched {
            Some(Ok(Launched {
                session: launched,
                notice,
                history,
            })) => {
                let history = match history {
                    Some(history) => history,
                    None => latest_page(&store, launched.logical_session_id).await,
                };
                LaunchEnd::Started(Box::new(StartedOutcome { launched, history }), notice)
            }
            Some(Err(error)) => LaunchEnd::Failed(error.into()),
            None => LaunchEnd::Cancelled,
        };
        let _ = results.send(SessionBgResult::Launch { op_id, end });
    });
}

pub(crate) fn spawn_start_session(
    op: LaunchOp,
    local_cwd: PathBuf,
    harness_id: Option<String>,
    model_id: Option<String>,
    notice: String,
) {
    spawn_launch(op, async move |store, orchestration| {
        let launched = start_new_session_raw(
            &store,
            &local_cwd,
            harness_id.as_deref(),
            model_id.as_deref(),
            orchestration,
        )
        .await?;
        Ok(Launched {
            session: launched,
            notice,
            history: None,
        })
    });
}

pub(crate) enum ResumeFolder {
    Saved,
    SavedOr(PathBuf),
    Chosen(PathBuf),
}

pub(crate) fn spawn_resume_session(
    op: LaunchOp,
    logical_session_id: Uuid,
    model_override: Option<String>,
    harness_override: Option<String>,
    folder: ResumeFolder,
) {
    let (op_id, results) = (op.op_id, op.results.clone());
    spawn_launch(op, async move |store, orchestration| {
        let harness = harness_override.clone();
        let saved = saved_conversation(&store, logical_session_id, harness).await;
        let history = saved.as_ref().ok().filter(|saved| saved.history.is_ok());
        let history = history.map(|saved| saved.history.clone());
        if let Ok(conversation) = saved {
            let conversation = Box::new(conversation);
            let _ = results.send(SessionBgResult::SavedConversation {
                op_id,
                conversation,
            });
        }
        let launched = resume_existing_raw(
            &store,
            logical_session_id,
            model_override.as_deref(),
            harness_override.as_deref(),
            &folder,
            orchestration,
        )
        .await?;
        let notice = t!(app::RESUMED_NOTICE, short = short_id(logical_session_id));
        Ok(Launched {
            session: launched,
            notice: notice.into_owned(),
            history,
        })
    });
}

async fn latest_page(store: &LocalEventStore, id: Uuid) -> LoadedPage {
    let page = store.history_page(id, None).await;
    page.map(Arc::new).map_err(|error| error.to_string())
}

async fn saved_conversation(
    store: &LocalEventStore,
    id: Uuid,
    harness_override: Option<String>,
) -> anyhow::Result<SavedConversation> {
    let binding = store.latest_binding(id).await?;
    Ok(SavedConversation {
        id,
        harness: harness_override.unwrap_or(binding.harness_id),
        folder: PathBuf::from(binding.cwd),
        history: latest_page(store, id).await,
    })
}

pub(crate) fn spawn_branch_session(
    op: LaunchOp,
    branch: Uuid,
    point: BranchPoint,
    harness_id: String,
    local_cwd: PathBuf,
) {
    spawn_launch(op, async move |store, orchestration| {
        let registry = store.load_registry().await?;
        let input = LaunchInput {
            registry: &registry,
            store: &store,
            cwd: Some(local_cwd.as_path()),
            folder_if_missing: None,
            harness_id: Some(&harness_id),
            model_id: None,
            resume: None,
            forms: true,
            orchestration: orchestration.as_ref(),
        };
        let launched = Box::pin(launch_session::start_branch(input, branch, point)).await?;
        let notice = t!(app::FORKED_NOTICE, short = short_id(branch));
        Ok(Launched {
            session: launched,
            notice: notice.into_owned(),
            history: None,
        })
    });
}

pub(crate) fn spawn_load_branch_page(
    store: LocalEventStore,
    point: BranchPoint,
    branch: Uuid,
    results: mpsc::UnboundedSender<SessionBgResult>,
) {
    tokio::spawn(async move {
        let page = branch_page(&store, point, branch)
            .await
            .map(Arc::new)
            .map_err(|error| format!("{error:#}"));
        let _ = results.send(SessionBgResult::BranchPage { branch, page });
    });
}

fn short_id(id: Uuid) -> String {
    id.to_string()[..8].to_owned()
}

pub(crate) struct SwitchHarnessRequest {
    pub op_id: u64,
    pub live: LiveSession,
    pub local_cwd: PathBuf,
    pub target: String,
    pub requested_by: SwitchRequester,
}

pub(crate) enum SwitchRequester {
    Bridge(mpsc::Sender<BridgeClientMessage>, Uuid),
    ConnectScreen,
}

pub(crate) async fn switch_live_harness(
    store: &LocalEventStore,
    live: &LiveSession,
    local_cwd: PathBuf,
    target: &str,
    cancel: &CancellationToken,
) -> anyhow::Result<SettingChange> {
    let registry = Arc::new(store.load_registry().await?);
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
        requested_by,
    } = req;
    tokio::spawn(async move {
        let outcome = switch_live_harness(&store, &live, local_cwd, &target, &cancel)
            .await
            .map_err(|error| redact_secrets(&format!("{error:#}")));
        let becomes_default = matches!(requested_by, SwitchRequester::ConnectScreen);
        if let SwitchRequester::Bridge(reply, request_id) = requested_by {
            if outcome.is_ok() {
                let _ = reply
                    .send(BridgeClientMessage::Controls {
                        controls: live.controls().await,
                    })
                    .await;
            }
            let (ok, payload) = match &outcome {
                Ok(_) => (true, serde_json::json!({"harness": target})),
                Err(error) => (false, error_payload(error)),
            };
            reply_bridge(&reply, request_id, ok, payload).await;
        }
        if outcome.is_ok() || !cancel.is_cancelled() {
            let _ = tx.send(SessionBgResult::Switched {
                op_id,
                target,
                becomes_default,
                outcome,
            });
        }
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
    let orchestration = orchestration_override;
    Box::pin(launch_session::start(LaunchInput {
        registry: &registry,
        store,
        cwd: Some(local_cwd),
        folder_if_missing: None,
        harness_id: Some(chosen_harness),
        model_id,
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
    harness_override: Option<&str>,
    folder: &ResumeFolder,
    orchestration_override: Option<ActiveOrchestration>,
) -> anyhow::Result<launch_session::LaunchedSession> {
    let registry = store.load_registry().await?;
    let orchestration = orchestration_override;
    Box::pin(launch_session::start(LaunchInput {
        registry: &registry,
        store,
        cwd: match folder {
            ResumeFolder::Chosen(folder) => Some(folder),
            _ => None,
        },
        folder_if_missing: match folder {
            ResumeFolder::SavedOr(folder) => Some(folder),
            _ => None,
        },
        harness_id: harness_override,
        model_id: model_override,
        resume: Some(logical_session_id),
        forms: true,
        orchestration: orchestration.as_ref(),
    }))
    .await
}

async fn return_waiting_prompts(store: &LocalEventStore, id: Uuid, state: &mut TuiState) {
    match store.take_waiting_prompts(id).await {
        Ok(unsent) if !unsent.is_empty() => {
            state
                .composer
                .editor
                .insert_before_draft(&unsent.join("\n\n"));
        }
        Ok(_) => {}
        Err(error) => state.show_lasting_error(&t!(app::HISTORY_LOAD_FAILED, error = error)),
    }
}

pub(crate) async fn finalize_active(
    started: StartedOutcome,
    store: &LocalEventStore,
    state: &mut TuiState,
) -> ActiveSession {
    let StartedOutcome { launched, history } = started;
    let is_new = launched.is_new;
    let folder = launched.local_cwd.clone();
    let named_on_command_line = launched
        .orchestration
        .clone()
        .filter(|_| state.session.tiers_named_on_command_line);
    let logical_session_id = launched.logical_session_id;
    state.session.orchestration = launched.orchestration;
    if let Ok(settings) = store.load_settings().await {
        state.follow_saved_tiers(&settings);
    }
    let controls = launched.session.controls().clone();
    if state.shows_conversation(logical_session_id) {
        state.session.harness = launched.harness_id;
        state.session.controls = controls;
        state.session.local_cwd = folder;
        state.session.branch_point = None;
    } else {
        state.reset_for_session(logical_session_id, launched.harness_id, controls);
        show_history(state, folder, history);
    }
    return_waiting_prompts(store, logical_session_id, state).await;
    state.session.session_connected = true;
    state.session.commands_expected_until = Some(Instant::now() + COMMANDS_ARRIVE_WITHIN);
    let live = LiveSession::start_local_with_policy(
        launched.session,
        store.clone(),
        logical_session_id,
        launched.session_lease,
        launched.local_cwd,
        named_on_command_line,
    );
    if let Some(mode) = live.active_mode().await {
        state.session.enter_mode(mode);
    }
    let decision_events = live.broker().subscribe();
    ActiveSession {
        live,
        logical_session_id,
        decision_events: Some(decision_events),
        is_kept_without_prompts: !is_new,
    }
}

pub(crate) fn show_history(state: &mut TuiState, folder: PathBuf, history: LoadedPage) {
    state.session.local_cwd = folder;
    match history {
        Ok(page) => apply_latest_page(state, page),
        Err(error) => {
            state.notifications.notice = t!(app::HISTORY_LOAD_FAILED, error = error).into_owned();
        }
    }
}

pub(crate) async fn open_pending_form(active: Option<&ActiveSession>, state: &mut TuiState) {
    let (Some(card), Some(active)) = (state.overlay.pending_forms.first(), active) else {
        return;
    };
    let decision_id = card.decision_id;
    state.overlay.form_minimized = false;
    if state.overlay.reveal_hidden_form(decision_id) {
        return;
    }
    if let Some(form) = form_from_broker(active.live.broker(), decision_id).await {
        state.overlay.overlay = Some(Overlay::Form(form));
    }
}

async fn form_from_broker(broker: &DecisionBroker, decision_id: Uuid) -> Option<FormState> {
    let cards = broker.cards().await;
    cards.into_iter().find_map(|card| match card {
        BrokerCard::Form(view) if view.card.decision_id == decision_id => {
            Some(FormState::from_view(&view))
        }
        _ => None,
    })
}
