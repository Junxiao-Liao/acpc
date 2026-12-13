use std::io;
use std::path::Path;

use acpc_core::LocalEventStore;
use acpc_core::harness_login::HarnessLoginAttempt;
use crossterm::event::{DisableMouseCapture, EnableMouseCapture};
use crossterm::execute;
use tokio::sync::mpsc;

use crate::remote_bridge::LiveBridge;
use crate::tui_app::background::{
    BgResult, ProbeRequest, SaveHarnessRequest, load_setup_snapshot, spawn_delete_harness,
    spawn_load_sessions, spawn_probe_harness, spawn_reload_setup, spawn_save_harness,
    spawn_set_harness_default_model, spawn_sync_registry,
};
use crate::tui_app::bridge::open_bridge;
use crate::tui_app::input::UiAction;
use crate::tui_app::overlay_state::{Overlay, SetupScreen, SetupStep};
use crate::tui_app::session_ops::{
    ActiveSession, SessionBgResult, StartSessionRequest, SwitchHarnessRequest,
    build_active_model_picker, open_pending_form, orchestration_from_apply, spawn_resume_session,
    spawn_start_session, spawn_switch_harness,
};
use crate::tui_app::state::{ToastKind, TuiState};

pub fn set_mouse_capture(enabled: bool) {
    if enabled {
        let _ = execute!(io::stdout(), EnableMouseCapture);
    } else {
        let _ = execute!(io::stdout(), DisableMouseCapture);
    }
}

pub fn toggle_copy_mode(state: &mut TuiState) {
    state.copy_mode = !state.copy_mode;
    if state.copy_mode {
        state.drag_selection = None;
        state.screen_selection = None;
        set_mouse_capture(false);
        state.set_toast(
            "Copy Mode ON (terminal selection active · Ctrl+S exit)",
            ToastKind::Info,
        );
    } else {
        set_mouse_capture(true);
        state.set_toast("Copy Mode OFF", ToastKind::Info);
    }
}

#[allow(clippy::too_many_arguments)]
pub async fn apply_idle_action(
    action: UiAction,
    active: &mut Option<ActiveSession>,
    store: &LocalEventStore,
    local_cwd: &Path,
    bridge: &mut Option<LiveBridge>,
    login_attempt: &mut Option<HarnessLoginAttempt>,
    bg_tx: &mpsc::UnboundedSender<BgResult>,
    sess_tx: &mpsc::UnboundedSender<SessionBgResult>,
    state: &mut TuiState,
    quitting: &mut bool,
) {
    match action {
        UiAction::None | UiAction::CancelTurn | UiAction::OpenFormModelPicker => {}
        UiAction::Quit => *quitting = true,
        UiAction::ToggleCopyMode => toggle_copy_mode(state),
        UiAction::SubmitPrompt(text) => {
            if let Some(live) = active.as_ref() {
                if let Err(error) = live.queue.submit(text).await {
                    state.set_toast(format!("Prompt error: {error}"), ToastKind::Error);
                }
            } else {
                let snapshot = load_setup_snapshot(store).await;
                let setup =
                    SetupScreen::from_snapshot(snapshot, true, SetupStep::Harnesses, "", None);
                state.overlay = Some(Overlay::Setup(Box::new(setup)));
                state.set_toast("Configure a harness first.", ToastKind::Info);
            }
        }
        UiAction::ResolvePermission(id, decision) => {
            if let Some(live) = active.as_ref() {
                let _ = live.broker.resolve(id, decision).await;
            }
        }
        UiAction::ResolveForm(id, decision) => {
            if let Some(live) = active.as_ref() {
                let _ = live.broker.resolve_form(id, decision).await;
            }
        }
        UiAction::OpenFormOverlay => open_pending_form(active.as_ref(), state).await,
        UiAction::OpenSetup(step) => {
            let snapshot = match state.cached_setup.clone() {
                Some(cached) => {
                    spawn_reload_setup(None, store.clone(), bg_tx.clone());
                    cached
                }
                None => {
                    let loaded = load_setup_snapshot(store).await;
                    state.cached_setup = Some(loaded.clone());
                    loaded
                }
            };
            let setup = SetupScreen::from_snapshot(
                snapshot,
                active.is_none(),
                step,
                &state.harness,
                state.controls.current_model.as_deref(),
            );
            state.overlay = Some(Overlay::Setup(Box::new(setup)));
        }
        UiAction::OpenModelPicker(query) => {
            let picker = build_active_model_picker(store, state, query).await;
            state.overlay = Some(Overlay::ModelPicker(Box::new(picker)));
        }
        UiAction::SyncRegistry => {
            let (op_id, cancel) = state.start_pending_op("Syncing ACP Registry...");
            spawn_sync_registry(op_id, store.clone(), cancel, bg_tx.clone());
        }
        UiAction::ProbeHarness {
            label,
            harness_id,
            harness,
            in_form,
        } => {
            let (op_id, cancel) = state.start_pending_op(format!("Probing '{label}'..."));
            spawn_probe_harness(
                store.clone(),
                ProbeRequest {
                    op_id,
                    label,
                    harness_id,
                    harness,
                    local_cwd: local_cwd.to_path_buf(),
                    in_form,
                },
                cancel,
                bg_tx.clone(),
            );
        }
        UiAction::ProbeActiveHarnessForPicker(harness_id) => {
            let found = state
                .cached_setup
                .as_ref()
                .and_then(|snap| {
                    snap.harnesses
                        .iter()
                        .find(|(id, _)| id == &harness_id)
                        .map(|(_, h)| h.clone())
                });
            let harness = match found {
                Some(h) => Some(h),
                None => store
                    .load_registry()
                    .await
                    .ok()
                    .and_then(|reg| reg.harness(&harness_id).ok().cloned()),
            };
            if let Some(harness) = harness {
                let (op_id, cancel) =
                    state.start_pending_op(format!("Probing '{harness_id}'..."));
                spawn_probe_harness(
                    store.clone(),
                    ProbeRequest {
                        op_id,
                        label: harness_id.clone(),
                        harness_id: Some(harness_id),
                        harness,
                        local_cwd: local_cwd.to_path_buf(),
                        in_form: false,
                    },
                    cancel,
                    bg_tx.clone(),
                );
            }
        }
        UiAction::SaveHarness {
            original_id,
            id,
            harness,
            discovered_models,
            auto_detect,
        } => {
            let label = if auto_detect && harness.args.is_empty() {
                format!("Detecting & saving '{id}'...")
            } else {
                format!("Saving '{id}'...")
            };
            let (op_id, cancel) = state.start_pending_op(label);
            spawn_save_harness(
                store.clone(),
                SaveHarnessRequest {
                    op_id,
                    original_id,
                    id,
                    harness,
                    local_cwd: local_cwd.to_path_buf(),
                    discovered_models,
                    auto_detect,
                },
                cancel,
                bg_tx.clone(),
            );
        }
        UiAction::DeleteHarness(id) => {
            let (op_id, _) = state.start_pending_op(format!("Removing '{id}'..."));
            spawn_delete_harness(op_id, store.clone(), id, bg_tx.clone());
        }
        UiAction::SetHarnessDefaultModel { id, model_id } => {
            let (op_id, _) = state.start_pending_op(format!("Updating model for '{id}'..."));
            spawn_set_harness_default_model(op_id, store.clone(), id, model_id, bg_tx.clone());
        }
        UiAction::SelectDefaultHarness(id) => {
            if let Some(cached) = state.cached_setup.as_mut() {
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
            if let Some(live) = active.as_ref()
                && state.harness != id
            {
                let (op_id, cancel) = state.start_pending_op(format!("Switching to '{id}'..."));
                spawn_switch_harness(
                    store.clone(),
                    SwitchHarnessRequest {
                        op_id,
                        logical_session_id: live.logical_session_id,
                        local_cwd: local_cwd.to_path_buf(),
                        from_harness: state.harness.clone(),
                        target: id,
                        post_model: None,
                    },
                    cancel,
                    sess_tx.clone(),
                );
            }
        }
        UiAction::ApplyFusion(apply) => {
            if apply.save_default {
                let mut next_settings = state
                    .cached_setup
                    .as_ref()
                    .map(|snap| snap.settings.clone())
                    .unwrap_or_default();
                next_settings.tier_mode = apply.tier_mode;
                next_settings.lead_harness = Some(apply.lead_harness.clone());
                next_settings.lead_model = apply.lead_model.clone();
                next_settings.middle_harness = apply.middle_harness.clone();
                next_settings.middle_model = apply.middle_model.clone();
                next_settings.worker_harness = apply.worker_harness.clone();
                next_settings.worker_model = apply.worker_model.clone();
                next_settings.allow_automated_workers = apply.allow_automated_workers;
                if let Some(cached) = state.cached_setup.as_mut() {
                    cached.settings = next_settings.clone();
                }
                if let Err(error) = store.save_settings(&next_settings).await {
                    state.set_toast(format!("Save tiers failed: {error}"), ToastKind::Error);
                    return;
                }
            }
            let next_orch = orchestration_from_apply(&apply);
            let orch_changed = state.orchestration != next_orch;
            state.orchestration = next_orch;
            if state.orchestration.is_some() {
                state.show_workers_pane = true;
            }
            if let Some(live) = active.as_mut() {
                if orch_changed {
                    let old_orch = std::mem::take(&mut live.orch_session);
                    old_orch.shutdown().await;
                    state.workers.clear();
                }
                if !apply.lead_harness.is_empty() && apply.lead_harness != state.harness {
                    let (op_id, cancel) =
                        state.start_pending_op(format!("Switching to '{}'...", apply.lead_harness));
                    spawn_switch_harness(
                        store.clone(),
                        SwitchHarnessRequest {
                            op_id,
                            logical_session_id: live.logical_session_id,
                            local_cwd: local_cwd.to_path_buf(),
                            from_harness: state.harness.clone(),
                            target: apply.lead_harness,
                            post_model: apply.lead_model,
                        },
                        cancel,
                        sess_tx.clone(),
                    );
                    return;
                }
                if let Some(model_id) = apply.lead_model.as_deref()
                    && state.controls.current_model.as_deref() != Some(model_id)
                {
                    match live.session.set_model(model_id).await {
                        Ok(()) => state.controls = live.session.controls().clone(),
                        Err(error) => {
                            state.set_toast(
                                format!("Model update failed: {error}"),
                                ToastKind::Error,
                            );
                            return;
                        }
                    }
                }
                state.set_toast(
                    format!("Tiers: {}", state.tier_summary()),
                    ToastKind::Success,
                );
            } else if !apply.lead_harness.is_empty() {
                let target = apply.lead_harness.clone();
                let (op_id, cancel) =
                    state.start_pending_op(format!("Connecting to '{target}'..."));
                spawn_start_session(
                    store.clone(),
                    StartSessionRequest {
                        op_id,
                        local_cwd: local_cwd.to_path_buf(),
                        harness_id: Some(target.clone()),
                        model_id: apply.lead_model,
                        import_native: None,
                        notice: format!("Connected to '{target}' ({}).", state.tier_summary()),
                    },
                    cancel,
                    sess_tx.clone(),
                );
            }
        }
        UiAction::OpenSwitchOverlay => {
            let harnesses: Vec<String> = match state.cached_setup.as_ref() {
                Some(cached) => {
                    spawn_reload_setup(None, store.clone(), bg_tx.clone());
                    cached.harnesses.iter().map(|(id, _)| id.clone()).collect()
                }
                None => store
                    .list_harnesses()
                    .await
                    .map(|map| map.into_keys().collect())
                    .unwrap_or_default(),
            };
            state.overlay = Some(Overlay::SwitchHarness {
                harnesses,
                selected: 0,
                scroll: 0,
            });
        }
        UiAction::SwitchHarness(target) => {
            if let Some(live) = active.as_ref()
                && !target.is_empty()
                && target != state.harness
            {
                let (op_id, cancel) = state.start_pending_op(format!("Switching to '{target}'..."));
                spawn_switch_harness(
                    store.clone(),
                    SwitchHarnessRequest {
                        op_id,
                        logical_session_id: live.logical_session_id,
                        local_cwd: local_cwd.to_path_buf(),
                        from_harness: state.harness.clone(),
                        target,
                        post_model: None,
                    },
                    cancel,
                    sess_tx.clone(),
                );
            }
        }
        UiAction::SelectModel(model_id) => {
            if let Some(live) = active.as_mut() {
                match live.session.set_model(&model_id).await {
                    Ok(()) => {
                        state.controls = live.session.controls().clone();
                        state.set_toast(format!("Model set to {model_id}."), ToastKind::Success);
                    }
                    Err(error) => {
                        state.set_toast(format!("Model update failed: {error}"), ToastKind::Error);
                    }
                }
            }
        }
        UiAction::SelectModelAndSaveDefault {
            harness_id,
            model_id,
        } => {
            let _ = store
                .set_harness_default_model(&harness_id, Some(&model_id))
                .await;
            if let Some(live) = active.as_mut() {
                match live.session.set_model(&model_id).await {
                    Ok(()) => {
                        state.controls = live.session.controls().clone();
                        state.set_toast(
                            format!(
                                "Model set to {model_id} & saved as default for '{harness_id}'."
                            ),
                            ToastKind::Success,
                        );
                    }
                    Err(error) => {
                        state.set_toast(
                            format!(
                                "Saved default for '{harness_id}'; live switch failed: {error}"
                            ),
                            ToastKind::Error,
                        );
                    }
                }
            }
        }
        UiAction::OpenSessionsOverlay => {
            let sessions = state.cached_sessions.clone();
            spawn_load_sessions(store.clone(), bg_tx.clone());
            state.overlay = Some(Overlay::Sessions {
                sessions,
                selected: 0,
                scroll: 0,
            });
        }
        UiAction::ResumeSession(id) => {
            if let Some(old) = active.take() {
                old.shutdown().await;
            }
            if let Some(old_bridge) = bridge.take() {
                old_bridge.cancel.cancel();
                state.bridge_active = false;
            }
            let (op_id, cancel) = state.start_pending_op("Resuming session...");
            spawn_resume_session(op_id, store.clone(), id, None, cancel, sess_tx.clone());
        }
        UiAction::NewSession => {
            if let Some(old) = active.take() {
                old.shutdown().await;
            }
            if let Some(old_bridge) = bridge.take() {
                old_bridge.cancel.cancel();
                state.bridge_active = false;
            }
            let (op_id, cancel) = state.start_pending_op("Starting new session...");
            spawn_start_session(
                store.clone(),
                StartSessionRequest {
                    op_id,
                    local_cwd: local_cwd.to_path_buf(),
                    harness_id: None,
                    model_id: None,
                    import_native: None,
                    notice: "Started a new session.".to_owned(),
                },
                cancel,
                sess_tx.clone(),
            );
        }
        UiAction::StartLogin => {
            let Ok(registry) = store.load_registry().await else {
                state.set_toast("Login failed: database unavailable.", ToastKind::Error);
                return;
            };
            let harness_name = state.harness.clone();
            match registry.harness(&harness_name) {
                Ok(harness) => match harness.login() {
                    Some(config) => match HarnessLoginAttempt::start(config, harness.env()) {
                        Ok(attempt) => {
                            let status = attempt.status().await;
                            *login_attempt = Some(attempt);
                            state.overlay = Some(Overlay::Login {
                                harness: harness_name,
                                status,
                            });
                        }
                        Err(error) => {
                            state.set_toast(format!("Login failed: {error}"), ToastKind::Error);
                        }
                    },
                    None => {
                        state.set_toast(
                            "Current harness has no configured login command.",
                            ToastKind::Info,
                        );
                    }
                },
                Err(error) => state.set_toast(format!("Login failed: {error}"), ToastKind::Error),
            }
        }
        UiAction::ConnectBridge { origin, token } => {
            if let Some(live) = active.as_ref() {
                if let Some(old) = bridge.take() {
                    old.cancel.cancel();
                }
                match open_bridge(live, store, local_cwd, &state.harness, origin, token).await {
                    Ok(opened) => {
                        *bridge = Some(opened);
                        state.bridge_active = true;
                        state.set_toast("Remote-control bridge connected.", ToastKind::Success);
                    }
                    Err(error) => {
                        state.bridge_active = false;
                        state.set_toast(format!("Bridge failed: {error}"), ToastKind::Error);
                    }
                }
            }
        }
        UiAction::DisconnectBridge => {
            if let Some(old) = bridge.take() {
                old.cancel.cancel();
            }
            state.bridge_active = false;
            state.set_toast("Remote-control bridge disconnected.", ToastKind::Info);
        }
    }
}
