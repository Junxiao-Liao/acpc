use std::io;
use std::path::Path;

use acpc_core::LocalEventStore;
use acpc_core::harness_login::HarnessLoginAttempt;
use acpc_protocol::orchestration::Tier;
use crossterm::event::{DisableMouseCapture, EnableMouseCapture};
use crossterm::execute;
use tokio::sync::mpsc;

use crate::remote_bridge::LiveBridge;
use crate::tui_app::background::{
    BgResult, FusionApplyRequest, PendingOpKind, ProbeRequest, SaveHarnessRequest,
    spawn_apply_fusion, spawn_delete_harness, spawn_load_harness_models, spawn_load_sessions,
    spawn_probe_harness, spawn_reload_setup, spawn_save_harness, spawn_set_harness_default_model,
    spawn_sync_registry,
};
use crate::tui_app::bridge::open_bridge;
use crate::tui_app::connect_actions::spawn_connect_current;
use crate::tui_app::history_actions;
use crate::tui_app::input::UiAction;
use crate::tui_app::overlay_state::{Overlay, SetupStep};
use crate::tui_app::preference_actions::{apply_mode, apply_set_theme, open_mode_picker};
use crate::tui_app::session_ops::{
    ActiveSession, SessionBgResult, SwitchHarnessRequest, build_active_model_picker,
    open_pending_form, orchestration_from_apply, spawn_resume_session, spawn_switch_harness,
};
use crate::tui_app::state::{RenderMetrics, ToastKind, TuiState};
use crate::tui_app::tier_picker_actions::{
    apply_tier_effort, open_setup_step, open_tier_effort_picker, open_tier_model_picker,
    spawn_picker_probe,
};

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
    metrics: &RenderMetrics,
    quitting: &mut bool,
) {
    match action {
        UiAction::None | UiAction::OpenFormModelPicker => {}
        UiAction::CancelTurn => {
            if let (Some(live), Some(turn_id)) = (active.as_ref(), state.active_turn) {
                let _ = live.live.cancel(turn_id).await;
            }
        }
        UiAction::Quit => *quitting = true,
        UiAction::ToggleCopyMode => toggle_copy_mode(state),
        UiAction::SubmitPrompt(text) => {
            if let Some(live) = active.as_ref() {
                if let Err(error) = live.live.submit(text.clone()).await {
                    state.editor.set_text(text);
                    state.set_toast(format!("Prompt error: {error}"), ToastKind::Error);
                }
            } else if state.pending_op_blocks_launch() {
                state.queued_launch_prompts.push(text);
                state.set_toast("Prompt queued until the session connects.", ToastKind::Info);
            } else if !spawn_connect_current(
                store,
                local_cwd,
                state,
                sess_tx,
                Some(text.clone()),
                None,
            ) {
                state.editor.set_text(text);
                open_setup_step(store, bg_tx, state, true, SetupStep::Harnesses, None);
                state.set_toast("Configure a harness first.", ToastKind::Info);
            }
        }
        UiAction::Connect => {
            let finished = match active.as_ref() {
                Some(live) => live.live.is_finished().await,
                None => false,
            };
            if active.is_some() && !finished {
                state.set_toast("Session is already connected.", ToastKind::Info);
            } else {
                if finished {
                    if let Some(old) = active.take() {
                        old.shutdown().await;
                    }
                    if let Some(old_bridge) = bridge.take() {
                        old_bridge.cancel.cancel();
                        state.bridge_active = false;
                    }
                }
                if !spawn_connect_current(store, local_cwd, state, sess_tx, None, None) {
                    state.set_toast("Configure a harness first.", ToastKind::Info);
                }
            }
        }
        UiAction::ImportNative(native) => {
            if history_actions::replace_with_disconnected_import(active, bridge, state).await
                && !spawn_connect_current(store, local_cwd, state, sess_tx, None, Some(native))
            {
                state.set_toast("Configure a harness first.", ToastKind::Info);
            }
        }
        UiAction::ResolvePermission(id, decision) => {
            if let Some(live) = active.as_ref() {
                let _ = live.live.broker().resolve(id, decision).await;
            }
            if state.pending_permissions.len() <= 1
                && state.notice == "Permission approval required."
            {
                state.notice.clear();
            }
        }
        UiAction::ResolveForm(id, decision) => {
            crate::tui_app::form_actions::resolve_form(active.as_ref(), state, id, decision).await;
        }
        UiAction::OpenFormOverlay => open_pending_form(active.as_ref(), state).await,
        UiAction::OpenSetup(step) => {
            open_setup_step(store, bg_tx, state, active.is_none(), step, None);
        }
        UiAction::OpenQuickCommand => {
            open_setup_step(
                store,
                bg_tx,
                state,
                active.is_none(),
                SetupStep::Harnesses,
                Some(QuickSetup::Command),
            );
        }
        UiAction::OpenQuickRegistry => {
            open_setup_step(
                store,
                bg_tx,
                state,
                active.is_none(),
                SetupStep::Harnesses,
                Some(QuickSetup::Registry),
            );
        }
        UiAction::OpenModelPicker(query) => {
            let (picker, needs_load) = build_active_model_picker(state, query);
            let harness_id = picker.harness_id.clone();
            let needs_probe = picker.effort_options.is_empty() && !harness_id.is_empty();
            state.overlay = Some(Overlay::ModelPicker(Box::new(picker)));
            if needs_load {
                let (op_id, _) =
                    state.start_pending_op(PendingOpKind::LoadingModels, "Loading models...");
                spawn_load_harness_models(op_id, store.clone(), harness_id.clone(), bg_tx.clone());
            } else if needs_probe {
                if let Some(Overlay::ModelPicker(picker)) = state.overlay.as_mut() {
                    picker.loading = true;
                }
                spawn_picker_probe(store, state, local_cwd, harness_id, bg_tx).await;
            }
        }
        UiAction::SyncRegistry => {
            let (op_id, cancel) =
                state.start_pending_op(PendingOpKind::SyncingRegistry, "Syncing ACP Registry...");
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
                format!("Probing '{label}'..."),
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
                },
                cancel,
                bg_tx.clone(),
            );
        }
        UiAction::ProbeActiveHarnessForPicker(harness_id) => {
            spawn_picker_probe(store, state, local_cwd, harness_id, bg_tx).await;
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
                    auto_detect,
                },
                cancel,
                bg_tx.clone(),
            );
        }
        UiAction::DeleteHarness(id) => {
            let (op_id, _) = state.start_pending_op(
                PendingOpKind::DeletingHarness,
                format!("Removing '{id}'..."),
            );
            spawn_delete_harness(op_id, store.clone(), id, bg_tx.clone());
        }
        UiAction::SetHarnessDefaultModel { id, model_id } => {
            let (op_id, _) = state.start_pending_op(
                PendingOpKind::UpdatingHarnessModel,
                format!("Updating model for '{id}'..."),
            );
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
                let (op_id, cancel) = state.start_pending_op(
                    PendingOpKind::SwitchingHarness,
                    format!("Switching to '{id}'..."),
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
        }
        UiAction::ApplyFusion(apply) => {
            let settings_to_save = apply.save_default.then(|| {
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
                next_settings.layering_policy = apply.layering_policy;
                next_settings.allow_automated_workers = apply.allow_automated_workers;
                if !state.approval_mode.trim().is_empty() {
                    next_settings.approval_mode = state.approval_mode.clone();
                }
                next_settings
            });
            let orchestration = orchestration_from_apply(&apply);
            let (op_id, cancel) = state.start_pending_op(
                PendingOpKind::ApplyingFusion,
                "Applying tier configuration...",
            );
            spawn_apply_fusion(
                store.clone(),
                FusionApplyRequest {
                    op_id,
                    apply,
                    orchestration,
                    settings_to_save,
                    live: active.as_ref().map(|live| live.live.clone()),
                    current_harness: state.harness.clone(),
                    current_model: state.controls.current_model.clone(),
                    local_cwd: local_cwd.to_path_buf(),
                },
                cancel,
                bg_tx.clone(),
            );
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
                let (op_id, cancel) = state.start_pending_op(
                    PendingOpKind::SwitchingHarness,
                    format!("Switching to '{target}'..."),
                );
                spawn_switch_harness(
                    store.clone(),
                    SwitchHarnessRequest {
                        op_id,
                        live: live.live.clone(),
                        local_cwd: local_cwd.to_path_buf(),
                        target,
                        post_model: None,
                        bridge_reply: None,
                    },
                    cancel,
                    sess_tx.clone(),
                );
            }
        }
        UiAction::OpenTierModelPicker { tier, query } => {
            open_tier_model_picker(state, store, local_cwd, bg_tx, tier, query).await;
        }
        UiAction::SelectTierModel {
            tier,
            harness_id,
            model_id,
            effort,
        } => {
            let mut live_note = None::<String>;
            if tier == Tier::Lead
                && let Some(live) = active.as_mut()
            {
                match live.live.set_model(model_id.clone()).await {
                    Ok(()) => {
                        state.controls = live.live.controls().await;
                        if let Some(level) = effort.as_deref()
                            && let Err(error) = live.live.set_thought_level(level.to_owned()).await
                        {
                            live_note = Some(format!("effort apply failed: {error}"));
                        }
                        state.controls = live.live.controls().await;
                    }
                    Err(error) => {
                        live_note = Some(format!("live apply failed: {error}"));
                    }
                }
            }
            match store
                .set_tier_preferences(tier, &harness_id, Some(&model_id), effort.as_deref(), None)
                .await
            {
                Ok(values) => {
                    if let Some(snapshot) = state.cached_setup.as_mut() {
                        snapshot
                            .tier_preferences
                            .insert((tier, harness_id.clone()), values);
                    }
                    if tier == Tier::Lead {
                        state.controls.current_model = Some(model_id.clone());
                    }
                    let scope = if tier == Tier::Lead && active.is_some() {
                        "applied"
                    } else {
                        "saved for next launch"
                    };
                    let kind = if live_note.is_some() {
                        ToastKind::Error
                    } else {
                        ToastKind::Success
                    };
                    let toast = match live_note {
                        Some(note) => {
                            format!("{} model {model_id} {scope}; {note}", tier.label())
                        }
                        None => format!("{} model {model_id} {scope}.", tier.label()),
                    };
                    state.set_toast(toast, kind);
                }
                Err(error) => {
                    state.set_toast(
                        format!("Model preference save failed: {error}"),
                        ToastKind::Error,
                    );
                }
            }
        }
        UiAction::OpenTierEffortPicker { tier, typed } => {
            open_tier_effort_picker(active.as_mut(), store, state, tier, typed).await;
        }
        UiAction::SetTierEffort {
            tier,
            harness_id,
            model_id,
            level,
        } => {
            apply_tier_effort(
                active.as_mut(),
                store,
                state,
                tier,
                &harness_id,
                model_id.as_deref(),
                &level,
            )
            .await;
        }
        UiAction::SelectModelAndSaveDefault {
            harness_id,
            model_id,
        } => {
            let _ = store
                .set_harness_default_model(&harness_id, Some(&model_id))
                .await;
            if let Some(live) = active.as_mut() {
                match live.live.set_model(model_id.clone()).await {
                    Ok(()) => {
                        state.controls = live.live.controls().await;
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
            let sessions = state.cached_sessions.clone();
            spawn_load_sessions(store.clone(), bg_tx.clone());
            state.overlay = Some(Overlay::Sessions {
                sessions,
                selected: 0,
                scroll: 0,
                query: Default::default(),
            });
        }
        UiAction::OpenSessionHistory(id) => {
            history_actions::replace_with_saved_history(active, bridge, store, state, id, bg_tx)
                .await;
        }
        UiAction::ResumeSession(id) => {
            if history_actions::busy_active(active).await {
                history_actions::busy_toast(state);
                return;
            }
            history_actions::shutdown_replacement(active, bridge, state).await;
            let (op_id, cancel) =
                state.start_pending_op(PendingOpKind::ResumingSession, "Resuming session...");
            spawn_resume_session(
                op_id,
                store.clone(),
                id,
                None,
                state.orchestration.clone(),
                None,
                cancel,
                sess_tx.clone(),
            );
        }
        UiAction::NewSession => {
            history_actions::replace_with_disconnected_new(active, bridge, state).await;
        }
        UiAction::LoadOlderHistory => {
            history_actions::load_older_history(store, state, metrics).await;
        }
        UiAction::JumpLatestHistory => {
            history_actions::jump_latest_history(store, state).await;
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

pub(crate) enum QuickSetup {
    Command,
    Registry,
}
