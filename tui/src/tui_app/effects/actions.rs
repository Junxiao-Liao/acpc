use std::path::Path;

use acpc_core::LocalEventStore;
use acpc_core::harness_login::HarnessLoginAttempt;
use tokio::sync::mpsc;

use rust_i18n::t;

use crate::remote_bridge::LiveBridge;
use crate::strings::app;
use crate::tui_app::background::{
    BgResult, FusionApplyRequest, PendingOpKind, ProbeRequest, SaveHarnessRequest,
    spawn_apply_fusion, spawn_delete_harness, spawn_load_sessions, spawn_probe_harness,
    spawn_reload_setup, spawn_save_harness, spawn_sync_registry,
};
use crate::tui_app::bridge_actions::{
    clear_bridge, disable_bridge, enable_bridge, open_bridge_overlay,
};
use crate::tui_app::connect_actions::spawn_connect_current;
use crate::tui_app::history_actions;
use crate::tui_app::input::UiAction;
use crate::tui_app::overlay_state::Overlay;
use crate::tui_app::preference_actions::{apply_mode, apply_set_theme, open_mode_picker};
use crate::tui_app::session_ops::{
    ActiveSession, ResumeSessionRequest, SessionBgResult, SwitchHarnessRequest, open_pending_form,
    orchestration_from_apply, spawn_resume_session, spawn_switch_harness,
};
use crate::tui_app::state::{RenderMetrics, ToastKind, TuiState};
use crate::tui_app::tiers_actions::{open_tiers, spawn_picker_probe};

pub(crate) struct IdleActionContext<'a> {
    pub active: &'a mut Option<ActiveSession>,
    pub store: &'a LocalEventStore,
    pub local_cwd: &'a Path,
    pub bridge: &'a mut Option<LiveBridge>,
    pub bridge_config: &'a mut Option<(String, String)>,
    pub login_attempt: &'a mut Option<HarnessLoginAttempt>,
    pub bg_tx: &'a mpsc::UnboundedSender<BgResult>,
    pub sess_tx: &'a mpsc::UnboundedSender<SessionBgResult>,
    pub state: &'a mut TuiState,
    pub metrics: &'a RenderMetrics,
    pub quitting: &'a mut bool,
}

pub(crate) async fn apply_idle_action(action: UiAction, ctx: IdleActionContext<'_>) {
    let IdleActionContext {
        active,
        store,
        local_cwd,
        bridge,
        bridge_config,
        login_attempt,
        bg_tx,
        sess_tx,
        state,
        metrics,
        quitting,
    } = ctx;
    match action {
        UiAction::None | UiAction::OpenFormModelPicker => {}
        UiAction::CancelTurn => {
            if let (Some(live), Some(turn_id)) = (active.as_ref(), state.session.active_turn) {
                let _ = live.live.cancel(turn_id).await;
            }
        }
        UiAction::Quit => *quitting = true,
        UiAction::SubmitPrompt(text) => {
            if let Some(live) = active.as_ref() {
                if let Err(error) = live.live.submit(text.clone()).await {
                    state.composer.editor.set_text(text);
                    state.set_toast(
                        t!(app::PROMPT_ERROR, error = error).into_owned(),
                        ToastKind::Error,
                    );
                }
            } else if state.pending_op_blocks_launch() {
                state.session.queued_launch_prompts.push(text);
                state.set_toast(t!(app::PROMPT_QUEUED).into_owned(), ToastKind::Info);
            } else if !spawn_connect_current(store, local_cwd, state, sess_tx, Some(text.clone())) {
                state.composer.editor.set_text(text);
                open_connect(store, bg_tx, state, false);
                state.set_toast(t!(app::CONNECT_HARNESS_FIRST).into_owned(), ToastKind::Info);
            }
        }
        UiAction::ResolvePermission(id, decision) => {
            if let Some(live) = active.as_ref() {
                let _ = live.live.broker().resolve(id, decision).await;
            }
            if state.overlay.pending_permissions.len() <= 1
                && state.notifications.notice == t!(app::PERMISSION_APPROVAL_REQUIRED)
            {
                state.notifications.notice.clear();
            }
        }
        UiAction::ResolveForm(id, decision) => {
            crate::tui_app::form_actions::resolve_form(active.as_ref(), state, id, decision).await;
        }
        UiAction::OpenFormOverlay => open_pending_form(active.as_ref(), state).await,
        UiAction::OpenTiers => {
            open_tiers(store, bg_tx, state);
        }
        UiAction::OpenConnect => {
            open_connect(store, bg_tx, state, false);
        }
        UiAction::SyncRegistry => {
            let (op_id, cancel) = state.start_pending_op(
                PendingOpKind::SyncingRegistry,
                t!(app::OP_SYNCING_REGISTRY).into_owned(),
            );
            spawn_sync_registry(op_id, store.clone(), cancel, bg_tx.clone());
        }
        UiAction::ProbeHarness {
            label,
            harness_id,
            harness,
            in_form,
        } => {
            let (op_id, cancel) = state.start_pending_op(
                PendingOpKind::ProbingHarness(label.clone()),
                t!(app::OP_PROBING, label = label).into_owned(),
            );
            spawn_probe_harness(
                store.clone(),
                ProbeRequest {
                    op_id,
                    label,
                    harness_id,
                    harness,
                    local_cwd: local_cwd.to_path_buf(),
                    in_form,
                    model_id: None,
                },
                cancel,
                bg_tx.clone(),
            );
        }
        UiAction::ProbeActiveHarnessForPicker {
            harness_id,
            model_id,
        } => {
            spawn_picker_probe(store, state, local_cwd, harness_id, model_id, bg_tx).await;
        }
        UiAction::SaveHarness {
            original_id,
            id,
            harness,
            discovered_models,
            discovered_effort_model,
            discovered_effort_options,
            default_effort,
            auto_detect,
        } => {
            let label = if auto_detect && harness.args.is_empty() {
                t!(app::OP_DETECTING_SAVING, id = id).into_owned()
            } else {
                t!(app::OP_SAVING, id = id).into_owned()
            };
            let (op_id, cancel) = state.start_pending_op(PendingOpKind::SavingHarness, label);
            spawn_save_harness(
                store.clone(),
                SaveHarnessRequest {
                    op_id,
                    original_id,
                    id,
                    harness,
                    local_cwd: local_cwd.to_path_buf(),
                    discovered_models,
                    discovered_effort_model,
                    discovered_effort_options,
                    default_effort,
                    auto_detect,
                },
                cancel,
                bg_tx.clone(),
            );
        }
        UiAction::DeleteHarness(id) => {
            let (op_id, _) = state.start_pending_op(
                PendingOpKind::DeletingHarness,
                t!(app::OP_REMOVING, id = id).into_owned(),
            );
            spawn_delete_harness(op_id, store.clone(), id, bg_tx.clone());
        }
        UiAction::SelectDefaultHarness(id) => {
            if let Some(cached) = state.session.cached_setup.as_mut() {
                cached.settings.lead_harness = Some(id.clone());
            }
            let store_bg = store.clone();
            let id_bg = id.clone();
            tokio::spawn(async move {
                if let Ok(mut settings) = store_bg.load_settings().await {
                    settings.lead_harness = Some(id_bg);
                    let _ = store_bg.save_settings(&settings).await;
                }
            });
            if let Some(live) = active.as_ref() {
                if state.session.harness != id {
                    let (op_id, cancel) = state.start_pending_op(
                        PendingOpKind::SwitchingHarness,
                        t!(app::OP_SWITCHING, id = id).into_owned(),
                    );
                    spawn_switch_harness(
                        store.clone(),
                        SwitchHarnessRequest {
                            op_id,
                            live: live.live.clone(),
                            local_cwd: local_cwd.to_path_buf(),
                            target: id,
                            post_model: None,
                            bridge_reply: None,
                        },
                        cancel,
                        sess_tx.clone(),
                    );
                }
            } else {
                state.session.harness = id;
            }
        }
        UiAction::ApplyFusion(apply) => {
            let settings_to_save = Some({
                let mut next_settings = state
                    .session
                    .cached_setup
                    .as_ref()
                    .map_or_default(|snap| snap.settings.clone());
                next_settings.tier_mode = apply.tier_mode;
                next_settings.lead_harness = Some(apply.lead_harness.clone());
                next_settings.lead_model = apply.lead_model.clone();
                next_settings.middle_harness = apply.middle_harness.clone();
                next_settings.middle_model = apply.middle_model.clone();
                next_settings.worker_harness = apply.worker_harness.clone();
                next_settings.worker_model = apply.worker_model.clone();
                next_settings.delegation_policy = apply.delegation_policy;
                next_settings.delegation_timeout_secs = apply.delegation_timeout_secs;
                next_settings.allow_automated_workers = apply.allow_automated_workers;
                if !state.session.approval_mode.trim().is_empty() {
                    next_settings.approval_mode = state.session.approval_mode.clone();
                }
                next_settings
            });
            let orchestration = orchestration_from_apply(&apply);
            let apply_to_session = apply.apply_to_session;
            let (op_id, cancel) = state.start_pending_op(
                PendingOpKind::ApplyingFusion,
                t!(app::OP_APPLYING_TIERS).into_owned(),
            );
            spawn_apply_fusion(
                store.clone(),
                FusionApplyRequest {
                    op_id,
                    apply,
                    orchestration,
                    settings_to_save,
                    live: if apply_to_session {
                        active.as_ref().map(|live| live.live.clone())
                    } else {
                        None
                    },
                    current_harness: state.session.harness.clone(),
                    current_model: state.session.controls.current_model.clone(),
                    local_cwd: local_cwd.to_path_buf(),
                },
                cancel,
                bg_tx.clone(),
            );
        }
        UiAction::OpenModePicker => open_mode_picker(state),
        UiAction::SetMode(mode_id) => {
            apply_mode(active.as_ref(), store, state, Some(&mode_id)).await;
        }
        UiAction::CycleMode => {
            apply_mode(active.as_ref(), store, state, None).await;
        }
        UiAction::SetTheme(theme) => {
            apply_set_theme(store, state, theme).await;
        }
        UiAction::OpenSessionsOverlay => {
            let sessions = state.session.cached_sessions.clone();
            spawn_load_sessions(store.clone(), bg_tx.clone());
            state.overlay.overlay = Some(Overlay::Sessions {
                sessions,
                selected: 0,
                scroll: 0,
                query: Default::default(),
            });
        }
        UiAction::ResumeSession(id) => {
            if history_actions::busy_active(active).await {
                history_actions::busy_toast(state);
                return;
            }
            history_actions::shutdown_replacement(active, bridge, state).await;
            let (op_id, cancel) = state.start_pending_op(
                PendingOpKind::ResumingSession,
                t!(app::OP_RESUMING).into_owned(),
            );
            spawn_resume_session(
                ResumeSessionRequest {
                    op_id,
                    store: store.clone(),
                    logical_session_id: id,
                    model_override: None,
                    orchestration: state.session.orchestration.clone(),
                    initial_prompt: None,
                },
                cancel,
                sess_tx.clone(),
            );
        }
        UiAction::ForkSession { up_to_seq } => {
            crate::tui_app::conversation_actions::fork_session(
                active, store, bridge, sess_tx, state, up_to_seq,
            )
            .await;
        }
        UiAction::OpenTreeOverlay => {
            crate::tui_app::conversation_actions::open_tree(active, store, state).await;
        }
        UiAction::ExportTranscript { path } => {
            crate::tui_app::conversation_actions::export_transcript(
                state,
                active.as_ref(),
                store,
                path,
            )
            .await;
        }
        UiAction::NewSession => {
            if history_actions::replace_with_disconnected_new(active, bridge, state).await
                && bridge_config.is_some()
            {
                spawn_connect_current(store, local_cwd, state, sess_tx, None);
            }
        }
        UiAction::LoadOlderHistory => {
            history_actions::load_older_history(store, state, metrics).await;
        }
        UiAction::JumpLatestHistory => {
            history_actions::jump_latest_history(store, state).await;
        }
        UiAction::StartLogin(harness_name) => {
            let Ok(registry) = store.load_registry().await else {
                state.set_toast(t!(app::LOGIN_DB_UNAVAILABLE).into_owned(), ToastKind::Error);
                return;
            };
            match registry.harness(&harness_name) {
                Ok(harness) => match harness.login() {
                    Some(config) => match HarnessLoginAttempt::start(config, harness.env()) {
                        Ok(attempt) => {
                            let status = attempt.status().await;
                            *login_attempt = Some(attempt);
                            if let Some(Overlay::Connect(connect)) = state.overlay.overlay.as_mut()
                            {
                                connect.login = Some((harness_name, status));
                            }
                        }
                        Err(error) => {
                            state.set_toast(
                                t!(app::LOGIN_FAILED, error = error).into_owned(),
                                ToastKind::Error,
                            );
                        }
                    },
                    None => {
                        state.set_toast(
                            t!(app::NO_LOGIN_COMMAND_CONFIGURED, id = harness_name).into_owned(),
                            ToastKind::Info,
                        );
                    }
                },
                Err(error) => state.set_toast(
                    t!(app::LOGIN_FAILED, error = error).into_owned(),
                    ToastKind::Error,
                ),
            }
        }
        UiAction::OpenBridgeOverlay => open_bridge_overlay(store, bridge_config, state).await,
        UiAction::EnableBridge { origin, token } => {
            enable_bridge(
                origin,
                token,
                crate::tui_app::bridge_actions::EnableBridgeContext {
                    active,
                    store,
                    local_cwd,
                    bridge,
                    bridge_config,
                    sess_tx,
                    state,
                },
            )
            .await;
        }
        UiAction::DisableBridge => disable_bridge(store, bridge_config, bridge, state).await,
        UiAction::ClearBridge => clear_bridge(store, bridge_config, bridge, state).await,
    }
}

pub(crate) fn open_connect(
    store: &LocalEventStore,
    bg_tx: &mpsc::UnboundedSender<BgResult>,
    state: &mut TuiState,
    first_run: bool,
) {
    let snapshot = state.session.cached_setup.clone().unwrap_or_default();
    let mut connect =
        crate::tui_app::connect_state::ConnectScreen::from_snapshot(snapshot, first_run);
    connect.loading = true;
    state.overlay.overlay = Some(Overlay::Connect(Box::new(connect)));
    let op_id = if state.notifications.pending_op.is_none() {
        let (op_id, _) = state.start_pending_op(
            PendingOpKind::LoadingSetup,
            t!(app::OP_LOADING_CLIENTS).into_owned(),
        );
        Some(op_id)
    } else {
        None
    };
    spawn_reload_setup(op_id, store.clone(), bg_tx.clone());
}
