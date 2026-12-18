use std::path::Path;

use acpc_core::LocalEventStore;
use tokio::sync::mpsc;

use crate::remote_bridge::LiveBridge;
use crate::tui_app::background::{BgResult, FusionOutcome, spawn_reload_setup};
use crate::tui_app::bridge::open_bridge;
use crate::tui_app::overlay_state::{Overlay, SetupScreen, SetupStep, format_cmd_line};
use crate::tui_app::session_ops::{ActiveSession, SessionBgResult, finalize_active};
use crate::tui_app::state::{ToastKind, TuiState};

fn close_finished_fusion_setup(state: &mut TuiState) {
    let should_close = matches!(
        state.overlay.as_ref(),
        Some(Overlay::Setup(setup))
            if setup.step == SetupStep::Tiers
                && setup.form.is_none()
                && setup.pending_consent.is_none()
                && setup.tier_dropdown.is_none()
    );
    if should_close {
        state.overlay = None;
    }
}

pub fn apply_bg_result(result: BgResult, state: &mut TuiState) {
    match result {
        BgResult::RegistrySynced { op_id, outcome } => {
            if !state.finish_pending_op(op_id) {
                return;
            }
            match outcome {
                Ok((catalog, snapshot)) => {
                    let count = catalog.agents.len();
                    state.cached_setup = Some(snapshot.clone());
                    if let Some(Overlay::Setup(setup)) = state.overlay.as_mut() {
                        let load_error = snapshot.load_error.clone();
                        setup.apply_snapshot(
                            snapshot,
                            &state.harness,
                            state.controls.current_model.as_deref(),
                        );
                        if let Some(error) = load_error {
                            setup.status = format!("Setup data load failed: {error}");
                            setup.status_is_error = true;
                        } else {
                            setup.status = format!("Synced {count} agent(s).");
                            setup.status_is_error = false;
                        }
                    }
                    if !matches!(state.overlay, Some(Overlay::Setup(_))) {
                        state.set_toast(format!("Synced {count} agent(s)."), ToastKind::Success);
                    }
                }
                Err(error) => {
                    if let Some(Overlay::Setup(setup)) = state.overlay.as_mut() {
                        setup.status = format!("Registry sync failed: {error}");
                        setup.status_is_error = true;
                    }
                    if !matches!(state.overlay, Some(Overlay::Setup(_))) {
                        state.set_toast(format!("Registry sync failed: {error}"), ToastKind::Error);
                    }
                }
            }
        }
        BgResult::HarnessProbed {
            op_id,
            label,
            harness_id,
            in_form,
            outcome,
        } => {
            if !state.finish_pending_op(op_id) {
                return;
            }
            match outcome {
                Ok((resolved, result)) => {
                    let summary = result.summary();
                    if let Some(id) = harness_id.as_deref()
                        && let Some(cached) = state.cached_setup.as_mut()
                    {
                        if !result.models.is_empty() {
                            cached
                                .harness_models
                                .insert(id.to_owned(), result.models.clone());
                        }
                        cached
                            .harness_effort_options
                            .insert(id.to_owned(), result.effort_options.clone());
                        if let Some(effort) = result.current_effort.clone() {
                            cached.harness_current_effort.insert(id.to_owned(), effort);
                        }
                        if let Some((_, existing)) =
                            cached.harnesses.iter_mut().find(|(hid, _)| hid == id)
                        {
                            *existing = resolved.clone();
                        }
                    }
                    if let Some(Overlay::Setup(setup)) = state.overlay.as_mut() {
                        if let Some(id) = harness_id.as_deref() {
                            if !result.models.is_empty() {
                                setup
                                    .harness_models
                                    .insert(id.to_owned(), result.models.clone());
                            }
                            setup
                                .harness_effort_options
                                .insert(id.to_owned(), result.effort_options.clone());
                            if let Some(effort) = result.current_effort.clone() {
                                setup.harness_current_effort.insert(id.to_owned(), effort);
                            }
                            if let Some((_, existing)) =
                                setup.configured.iter_mut().find(|(hid, _)| hid == id)
                            {
                                *existing = resolved.clone();
                            }
                        }
                        if in_form && let Some(form) = setup.form.as_mut() {
                            let resolved_cmd = format_cmd_line(&resolved.command, &resolved.args);
                            if !resolved_cmd.is_empty() {
                                form.command_line.set_value(resolved_cmd);
                            }
                            form.probe_status = Some(Ok(summary.clone()));
                            if !result.models.is_empty() {
                                form.probed_models = result.models.clone();
                            }
                            return;
                        }
                        setup.status = format!("Probe '{label}': {summary}");
                        setup.status_is_error = false;
                    } else if let Some(Overlay::ModelPicker(picker)) = state.overlay.as_mut()
                        && harness_id.as_deref() == Some(picker.harness_id.as_str())
                    {
                        if !result.models.is_empty() {
                            picker.models = result.models.clone();
                            picker.selected = 0;
                            picker.scroll = 0;
                        }
                        picker.effort_options = result.effort_options.clone();
                        picker.effort_selected = result
                            .current_effort
                            .as_deref()
                            .and_then(|current| {
                                picker.effort_options.iter().position(|choice| {
                                    choice.value.eq_ignore_ascii_case(current)
                                        || choice.name.eq_ignore_ascii_case(current)
                                })
                            })
                            .unwrap_or(0);
                        picker.loading = false;
                    }
                    if !matches!(state.overlay, Some(Overlay::Setup(_))) {
                        state.set_toast(format!("Probe '{label}': {summary}"), ToastKind::Success);
                    }
                }
                Err(error) => {
                    if let Some(Overlay::Setup(setup)) = state.overlay.as_mut() {
                        if in_form && let Some(form) = setup.form.as_mut() {
                            form.probe_status = Some(Err(error.clone()));
                            return;
                        }
                        setup.status = format!("Probe '{label}' failed: {error}");
                        setup.status_is_error = true;
                    }
                    if !matches!(state.overlay, Some(Overlay::Setup(_))) {
                        state.set_toast(
                            format!("Probe '{label}' failed: {error}"),
                            ToastKind::Error,
                        );
                    }
                }
            }
        }
        BgResult::SetupLoaded { op_id, snapshot } => {
            if let Some(id) = op_id {
                state.finish_pending_op(id);
            }
            state.cached_setup = Some(snapshot.clone());
            let active_harness = state.harness.clone();
            let active_model = state.controls.current_model.clone();
            match state.overlay.as_mut() {
                Some(Overlay::Setup(setup)) => {
                    let load_error = snapshot.load_error.clone();
                    setup.apply_snapshot(snapshot, &active_harness, active_model.as_deref());
                    if let Some(error) = load_error {
                        setup.status = format!("Setup data load failed: {error}");
                        setup.status_is_error = true;
                    }
                }
                Some(Overlay::ModelPicker(picker)) => {
                    if let Some(setup) = picker.return_to_setup.as_mut() {
                        setup.apply_snapshot(snapshot, &active_harness, active_model.as_deref());
                    }
                }
                Some(Overlay::SwitchHarness {
                    harnesses,
                    selected,
                    ..
                }) => {
                    *harnesses = snapshot.harnesses.into_iter().map(|(id, _)| id).collect();
                    *selected = (*selected).min(harnesses.len().saturating_sub(1));
                }
                _ => {}
            }
        }
        BgResult::SessionsLoaded { sessions } => match sessions {
            Ok(sessions) => {
                state.cached_sessions = sessions.clone();
                if let Some(Overlay::Sessions {
                    sessions: shown,
                    selected,
                    ..
                }) = state.overlay.as_mut()
                {
                    *shown = sessions;
                    *selected = (*selected).min(shown.len().saturating_sub(1));
                }
            }
            Err(error) => {
                state.set_toast(
                    format!("Recent sessions load failed: {error}"),
                    ToastKind::Error,
                );
            }
        },
        BgResult::HistoryLoaded {
            op_id,
            session_id,
            outcome,
        } => {
            if !state.finish_pending_op(op_id) || state.logical_session_id != Some(session_id) {
                return;
            }
            match outcome {
                Ok(page) => {
                    crate::tui_app::history_view::apply_latest_page(state, page);
                    state.set_toast(
                        "Viewing saved history; /connect resumes it or type to connect and send.",
                        ToastKind::Info,
                    );
                }
                Err(error) => {
                    state.set_toast(format!("History load failed: {error}"), ToastKind::Error);
                }
            }
        }
        BgResult::FusionApplied { op_id, outcome } => {
            if !state.finish_pending_op(op_id) {
                return;
            }
            let outcome = match outcome {
                Ok(outcome) => outcome,
                Err(error) => {
                    close_finished_fusion_setup(state);
                    state.set_toast(format!("Tier update failed: {error}"), ToastKind::Error);
                    return;
                }
            };
            let FusionOutcome {
                apply,
                orchestration,
                saved_settings,
                switched_to,
                controls,
                model_error,
            } = *outcome;
            if let Some(settings) = saved_settings
                && let Some(cached) = state.cached_setup.as_mut()
            {
                cached.settings = settings;
            }
            let orchestration_changed = state.orchestration != orchestration;
            state.orchestration = orchestration;
            if orchestration_changed {
                state.clear_worker_tree();
                state.show_workers_pane = state.orchestration.is_some();
            }
            let has_live = controls.is_some();
            if let Some(controls) = controls {
                state.controls = controls;
            }
            if let Some(target) = switched_to.clone() {
                state.harness = target;
                state.clear_worker_tree();
            } else if !has_live && !apply.lead_harness.is_empty() {
                state.harness = apply.lead_harness.clone();
                state.controls.current_model = apply.lead_model.clone();
            }
            if let Some(error) = model_error {
                let message = match switched_to {
                    Some(target) => format!("Switched to {target}; model update failed: {error}"),
                    None => format!("Tier model update failed: {error}"),
                };
                close_finished_fusion_setup(state);
                state.set_toast(message, ToastKind::Error);
                return;
            }
            let message = match (switched_to, has_live) {
                (Some(target), _) => format!("Switched to {target}."),
                (None, true) => format!("Tiers: {}", state.tier_summary()),
                (None, false) => format!(
                    "Tiers: {} · connect on first send or /connect",
                    state.tier_summary()
                ),
            };
            close_finished_fusion_setup(state);
            state.set_toast(message, ToastKind::Success);
        }
        BgResult::HarnessModelsLoaded {
            op_id,
            harness_id,
            outcome,
        } => {
            state.finish_pending_op(op_id);
            match outcome {
                Ok(models) => {
                    if let Some(cached) = state.cached_setup.as_mut() {
                        cached
                            .harness_models
                            .insert(harness_id.clone(), models.clone());
                    }
                    if let Some(Overlay::ModelPicker(picker)) = state.overlay.as_mut()
                        && picker.harness_id == harness_id
                    {
                        picker.models = models;
                        picker.loading = false;
                        picker.selected = 0;
                        picker.scroll = 0;
                    }
                }
                Err(error) => {
                    if let Some(Overlay::ModelPicker(picker)) = state.overlay.as_mut()
                        && picker.harness_id == harness_id
                    {
                        picker.loading = false;
                    }
                    state.set_toast(format!("Model load failed: {error}"), ToastKind::Error);
                }
            }
        }
        BgResult::HarnessSaved {
            op_id,
            id,
            snapshot,
            note,
            error,
        } => {
            state.finish_pending_op(op_id);
            if let Some(err) = error {
                if let Some(Overlay::Setup(setup)) = state.overlay.as_mut() {
                    if let Some(form) = setup.form.as_mut() {
                        form.error = err.clone();
                    } else {
                        setup.status = format!("Save failed: {err}");
                        setup.status_is_error = true;
                    }
                }
                if !matches!(state.overlay, Some(Overlay::Setup(_))) {
                    state.set_toast(format!("Save failed: {err}"), ToastKind::Error);
                }
                return;
            }
            state.cached_setup = Some(snapshot.clone());
            let load_error = snapshot.load_error.clone();
            let saved_msg = match note {
                Some(extra) => format!("Saved '{id}' ({extra})."),
                None => format!("Saved '{id}'."),
            };
            if let Some(Overlay::Setup(setup)) = state.overlay.as_mut() {
                setup.form = None;
                setup.pending_consent = None;
                setup.apply_snapshot(
                    snapshot,
                    &state.harness,
                    state.controls.current_model.as_deref(),
                );
                if let Some(error) = load_error {
                    setup.status = format!("Setup data load failed: {error}");
                    setup.status_is_error = true;
                } else {
                    setup.status = saved_msg.clone();
                    setup.status_is_error = false;
                }
            }
            if !matches!(state.overlay, Some(Overlay::Setup(_))) {
                state.set_toast(saved_msg, ToastKind::Success);
            }
        }
        BgResult::HarnessDeleted {
            op_id,
            id,
            snapshot,
            error,
        } => {
            state.finish_pending_op(op_id);
            if let Some(err) = error {
                if let Some(Overlay::Setup(setup)) = state.overlay.as_mut() {
                    setup.status = format!("Delete failed: {err}");
                    setup.status_is_error = true;
                } else {
                    state.set_toast(format!("Delete failed: {err}"), ToastKind::Error);
                }
                return;
            }
            state.cached_setup = Some(snapshot.clone());
            let load_error = snapshot.load_error.clone();
            if let Some(Overlay::Setup(setup)) = state.overlay.as_mut() {
                setup.apply_snapshot(
                    snapshot,
                    &state.harness,
                    state.controls.current_model.as_deref(),
                );
                if let Some(error) = load_error {
                    setup.status = format!("Setup data load failed: {error}");
                    setup.status_is_error = true;
                } else {
                    setup.status = format!("Removed '{id}'.");
                    setup.status_is_error = false;
                }
            }
            if !matches!(state.overlay, Some(Overlay::Setup(_))) {
                state.set_toast(format!("Removed '{id}'."), ToastKind::Info);
            }
        }
        BgResult::HarnessModelUpdated {
            op_id,
            id,
            model_id,
            snapshot,
            error,
        } => {
            state.finish_pending_op(op_id);
            if let Some(err) = error {
                if let Some(Overlay::Setup(setup)) = state.overlay.as_mut() {
                    setup.status = format!("Model update failed: {err}");
                    setup.status_is_error = true;
                } else {
                    state.set_toast(format!("Model update failed: {err}"), ToastKind::Error);
                }
                return;
            }
            state.cached_setup = Some(snapshot.clone());
            let load_error = snapshot.load_error.clone();
            let desc = model_id.as_deref().unwrap_or("default");
            if let Some(Overlay::Setup(setup)) = state.overlay.as_mut() {
                setup.apply_snapshot(
                    snapshot,
                    &state.harness,
                    state.controls.current_model.as_deref(),
                );
                if let Some(error) = load_error {
                    setup.status = format!("Setup data load failed: {error}");
                    setup.status_is_error = true;
                } else {
                    setup.status = format!("'{id}' default model: {desc}");
                    setup.status_is_error = false;
                }
            }
            if !matches!(state.overlay, Some(Overlay::Setup(_))) {
                state.set_toast(format!("'{id}' model: {desc}"), ToastKind::Success);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub async fn apply_session_bg_result(
    result: SessionBgResult,
    active: &mut Option<ActiveSession>,
    bridge: &mut Option<LiveBridge>,
    pending_bridge: &mut Option<(String, String)>,
    store: &LocalEventStore,
    local_cwd: &Path,
    bg_tx: &mpsc::UnboundedSender<BgResult>,
    state: &mut TuiState,
) {
    match result {
        SessionBgResult::Started {
            op_id,
            outcome,
            notice,
            initial_prompt,
        } => {
            let current = state.finish_pending_op(op_id);
            match outcome {
                Ok(launched) if !current => {
                    launched.launched.session.shutdown().await;
                    if let Some(text) = initial_prompt {
                        state.editor.set_text(text);
                    }
                }
                Ok(launched) => {
                    if let Some(old) = active.as_ref()
                        && !old.live.is_idle().await
                    {
                        launched.launched.session.shutdown().await;
                        if let Some(text) = initial_prompt {
                            state.editor.set_text(text);
                        }
                        state.set_toast(
                            "Existing session has active or queued work; launch discarded.",
                            ToastKind::Error,
                        );
                        return;
                    }
                    if let Some(old_bridge) = bridge.take() {
                        old_bridge.cancel.cancel();
                        state.bridge_active = false;
                    }
                    if let Some(old) = active.take() {
                        old.shutdown().await;
                    }
                    let started = finalize_active(*launched, store, state).await;
                    if let Some(text) = initial_prompt
                        && let Err(error) = started.live.submit(text.clone()).await
                    {
                        state.editor.set_text(text);
                        state.set_toast(format!("Prompt error: {error}"), ToastKind::Error);
                    }
                    let queued = std::mem::take(&mut state.queued_launch_prompts);
                    for text in queued {
                        if let Err(error) = started.live.submit(text.clone()).await {
                            state.queued_launch_prompts.push(text);
                            state.set_toast(
                                format!("Queued prompt error: {error}"),
                                ToastKind::Error,
                            );
                            break;
                        }
                    }
                    if let Some((host, token)) = pending_bridge.take()
                        && let Ok(opened) =
                            open_bridge(&started, store, local_cwd, &state.harness, host, token)
                                .await
                    {
                        state.bridge_active = true;
                        *bridge = Some(opened);
                    }
                    *active = Some(started);
                    state.overlay = None;
                    state.set_toast(notice, ToastKind::Success);
                }
                Err(error) => {
                    if let Some(text) = initial_prompt {
                        state.editor.set_text(text);
                    }
                    state.set_toast(format!("Launch failed: {error}"), ToastKind::Error);
                    if active.is_none() && state.harness.is_empty() {
                        let snapshot = state.cached_setup.clone().unwrap_or_default();
                        let mut setup = SetupScreen::from_snapshot(
                            snapshot,
                            true,
                            SetupStep::Harnesses,
                            "",
                            None,
                        );
                        setup.loading = true;
                        setup.status = format!("Launch failed: {error}");
                        setup.status_is_error = true;
                        state.overlay = Some(Overlay::Setup(Box::new(setup)));
                        spawn_reload_setup(None, store.clone(), bg_tx.clone());
                    }
                }
            }
        }
        SessionBgResult::Switched {
            op_id,
            target,
            outcome,
            post_model_outcome,
        } => {
            state.finish_pending_op(op_id);
            match outcome {
                Ok(()) => {
                    if let Some(live) = active.as_ref() {
                        state.controls = live.live.controls().await;
                    }
                    state.harness = target.clone();
                    state.workers.clear();
                    if let Some(Err(error)) = post_model_outcome {
                        state.set_toast(
                            format!("Switched to {target}; model update failed: {error}"),
                            ToastKind::Error,
                        );
                    } else {
                        state.set_toast(format!("Switched to {target}."), ToastKind::Success);
                    }
                }
                Err(error) => {
                    state.set_toast(format!("Switch failed: {error}"), ToastKind::Error);
                }
            }
        }
    }
}
