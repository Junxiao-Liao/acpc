use acpc_core::{LocalEventStore, LocalSettings};
use rust_i18n::t;
use tokio::sync::mpsc;
use uuid::Uuid;

use crate::strings::{app, connect};
use crate::tui_app::AppLaunch;
use crate::tui_app::background::{
    BgResult, PendingOpKind, SetupSnapshot, load_startup_snapshot, spawn_load_sessions,
    spawn_reload_setup,
};
use crate::tui_app::connect_state::ConnectScreen;
use crate::tui_app::overlay_state::Overlay;
use crate::tui_app::session_ops::{
    ResumeSessionRequest, SessionBgResult, StartSessionRequest, spawn_resume_session,
    spawn_start_session,
};
use crate::tui_app::state::TuiState;
use crate::tui_app::theme::{ThemeId, set_active_theme};

const PROMPT_HISTORY_LIMIT: usize = 100;

pub(super) struct StartupOutcome {
    pub(super) state: TuiState,
    pub(super) bridge_config: Option<(String, String)>,
}

pub(super) async fn start_app(
    launch: &AppLaunch,
    bg_tx: &mpsc::UnboundedSender<BgResult>,
    sess_tx: &mpsc::UnboundedSender<SessionBgResult>,
) -> StartupOutcome {
    let store = &launch.store;
    let mut state = TuiState::new(launch.local_cwd.clone());
    state.composer.history_store = Some(store.clone());
    if let Ok(prompts) = store
        .load_prompt_history(&launch.local_cwd.to_string_lossy(), PROMPT_HISTORY_LIMIT)
        .await
    {
        state.composer.history = prompts;
    }
    let (snapshot, startup_error) = match Box::pin(load_startup_snapshot(store)).await {
        Ok(snapshot) => (snapshot, None),
        Err(error) => (SetupSnapshot::default(), Some(error)),
    };
    set_active_theme(ThemeId::parse(&snapshot.settings.theme).unwrap_or(ThemeId::Auto));
    state.session.approval_mode = snapshot.settings.approval_mode.clone();
    state.session.orchestration = launch
        .orchestration_override
        .clone()
        .or_else(|| snapshot.settings.active_orchestration());
    state.session.harness = initial_harness(launch, &snapshot);
    state.session.controls.current_model = initial_model(launch, &snapshot, &state.session.harness);
    if let Some(error) = startup_error {
        state.notifications.notice =
            t!(app::STARTUP_SETTINGS_LOAD_FAILED, error = error).into_owned();
    }
    let requested_bridge = launch.bridge_host.clone().zip(launch.bridge_token.clone());
    let bridge_config = match requested_bridge {
        Some(requested) => Some(requested),
        None => saved_bridge(store, &snapshot.settings).await,
    };
    state.session.cached_setup = Some(snapshot.clone());
    spawn_load_sessions(store.clone(), bg_tx.clone());
    if snapshot.harnesses.is_empty() && state.notifications.notice.is_empty() {
        state.overlay.overlay = Some(Overlay::Connect(Box::new(ConnectScreen::from_snapshot(
            snapshot, true,
        ))));
        spawn_reload_setup(None, store.clone(), bg_tx.clone());
    } else if launch.open_resume_picker {
        open_resume_picker(store, &mut state).await;
    } else if let Some(id) = launch.resume_id {
        resume_requested_session(launch, id, &mut state, sess_tx);
    } else if bridge_config.is_some() {
        connect_initial_harness(launch, &mut state, sess_tx);
    }
    StartupOutcome {
        state,
        bridge_config,
    }
}

fn initial_harness(launch: &AppLaunch, snapshot: &SetupSnapshot) -> String {
    let configured_lead = || {
        snapshot
            .settings
            .lead_harness
            .clone()
            .filter(|id| snapshot.harnesses.iter().any(|(known, _)| known == id))
    };
    let first_configured = || snapshot.harnesses.first().map(|(id, _)| id.clone());
    launch
        .harness_override
        .clone()
        .or_else(configured_lead)
        .or_else(first_configured)
        .unwrap_or_default()
}

fn initial_model(launch: &AppLaunch, snapshot: &SetupSnapshot, harness: &str) -> Option<String> {
    let saved_lead_model = || {
        (snapshot.settings.lead_harness.as_deref() == Some(harness))
            .then(|| snapshot.settings.lead_model.clone())
            .flatten()
    };
    let harness_default = || {
        snapshot
            .harnesses
            .iter()
            .find(|(id, _)| id == harness)
            .and_then(|(_, configured)| configured.default_model().map(str::to_owned))
    };
    launch
        .model_override
        .clone()
        .or_else(saved_lead_model)
        .or_else(harness_default)
}

async fn saved_bridge(
    store: &LocalEventStore,
    settings: &LocalSettings,
) -> Option<(String, String)> {
    if !settings.bridge_enabled {
        return None;
    }
    let origin = settings.bridge_origin.clone()?;
    let token = store.load_bridge_token().await.ok().flatten()?;
    Some((origin, token))
}

async fn open_resume_picker(store: &LocalEventStore, state: &mut TuiState) {
    match store.recent_sessions().await {
        Ok(sessions) => {
            state.session.cached_sessions = sessions.clone();
            state.overlay.overlay = Some(Overlay::Sessions {
                sessions,
                selected: 0,
                scroll: 0,
                query: Default::default(),
            });
        }
        Err(error) => {
            state.notifications.notice =
                t!(app::RECENT_SESSIONS_LOAD_FAILED, error = error).into_owned();
        }
    }
}

fn resume_requested_session(
    launch: &AppLaunch,
    id: Uuid,
    state: &mut TuiState,
    sess_tx: &mpsc::UnboundedSender<SessionBgResult>,
) {
    state.session.logical_session_id = Some(id);
    let (op_id, cancel) = state.start_pending_op(
        PendingOpKind::ResumingSession,
        t!(app::OP_RESUMING).into_owned(),
    );
    spawn_resume_session(
        ResumeSessionRequest {
            op_id,
            store: launch.store.clone(),
            logical_session_id: id,
            model_override: launch.model_override.clone(),
            orchestration: state.session.orchestration.clone(),
            initial_prompt: None,
        },
        cancel,
        sess_tx.clone(),
    );
}

fn connect_initial_harness(
    launch: &AppLaunch,
    state: &mut TuiState,
    sess_tx: &mpsc::UnboundedSender<SessionBgResult>,
) {
    let harness = state.session.harness.clone();
    let (op_id, cancel) = state.start_pending_op(
        PendingOpKind::ConnectingSession,
        t!(connect::CONNECTING_TO, id = harness).into_owned(),
    );
    spawn_start_session(
        launch.store.clone(),
        StartSessionRequest {
            op_id,
            local_cwd: launch.local_cwd.clone(),
            notice: t!(connect::CONNECTED_NOTICE, id = harness).into_owned(),
            harness_id: launch
                .harness_override
                .clone()
                .or_else(|| (!harness.is_empty()).then_some(harness)),
            model_id: state.session.controls.current_model.clone(),
            orchestration: state.session.orchestration.clone(),
            initial_prompt: None,
        },
        cancel,
        sess_tx.clone(),
    );
}
