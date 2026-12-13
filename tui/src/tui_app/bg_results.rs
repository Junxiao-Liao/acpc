use std::path::Path;

use acpc_core::LocalEventStore;

use crate::remote_bridge::LiveBridge;
use crate::tui_app::background::{BgResult, load_setup_snapshot};
use crate::tui_app::bridge::open_bridge;
use crate::tui_app::overlay_state::{Overlay, SetupScreen, SetupStep, format_cmd_line};
use crate::tui_app::session_ops::{ActiveSession, SessionBgResult, finalize_active};
use crate::tui_app::state::{ToastKind, TuiState};

pub fn apply_bg_result(result: BgResult, state: &mut TuiState) {
    match result {
        BgResult::RegistrySynced { op_id, outcome } => {
            state.finish_pending_op(op_id);
            match outcome {
                Ok((catalog, snapshot)) => {
                    let count = catalog.agents.len();
                    state.cached_setup = Some(snapshot.clone());
                    if let Some(Overlay::Setup(setup)) = state.overlay.as_mut() {
                        setup.apply_snapshot(
                            snapshot,
                            &state.harness,
                            state.controls.current_model.as_deref(),
                        );
                        setup.status = format!("Synced {count} agent(s).");
                        setup.status_is_error = false;
                    }
                    state.set_toast(format!("Synced {count} agent(s)."), ToastKind::Success);
                }
                Err(error) => {
                    if let Some(Overlay::Setup(setup)) = state.overlay.as_mut() {
                        setup.status = format!("Registry sync failed: {error}");
                        setup.status_is_error = true;
                    }
                    state.set_toast(format!("Registry sync failed: {error}"), ToastKind::Error);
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
            state.finish_pending_op(op_id);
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
                        && !result.models.is_empty()
                    {
                        picker.models = result.models.clone();
                        picker.selected = 0;
                        picker.scroll = 0;
                    }
                    state.set_toast(format!("Probe '{label}': {summary}"), ToastKind::Success);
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
                    state.set_toast(format!("Probe '{label}' failed: {error}"), ToastKind::Error);
                }
            }
        }
        BgResult::SetupLoaded { op_id, snapshot } => {
            if let Some(id) = op_id {
                state.finish_pending_op(id);
            }
            state.cached_setup = Some(snapshot.clone());
            if let Some(Overlay::Setup(setup)) = state.overlay.as_mut() {
                setup.apply_snapshot(
                    snapshot,
                    &state.harness,
                    state.controls.current_model.as_deref(),
                );
            } else if let Some(Overlay::SwitchHarness {
                harnesses,
                selected,
                ..
            }) = state.overlay.as_mut()
            {
                *harnesses = snapshot.harnesses.into_iter().map(|(id, _)| id).collect();
                *selected = (*selected).min(harnesses.len().saturating_sub(1));
            }
        }
        BgResult::SessionsLoaded { sessions } => {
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
                state.set_toast(format!("Save failed: {err}"), ToastKind::Error);
                return;
            }
            state.cached_setup = Some(snapshot.clone());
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
                setup.status = saved_msg.clone();
                setup.status_is_error = false;
            }
            state.set_toast(saved_msg, ToastKind::Success);
        }
        BgResult::HarnessDeleted {
            op_id,
            id,
            snapshot,
            error,
        } => {
            state.finish_pending_op(op_id);
            if let Some(err) = error {
                state.set_toast(format!("Delete failed: {err}"), ToastKind::Error);
                return;
            }
            state.cached_setup = Some(snapshot.clone());
            if let Some(Overlay::Setup(setup)) = state.overlay.as_mut() {
                setup.apply_snapshot(
                    snapshot,
                    &state.harness,
                    state.controls.current_model.as_deref(),
                );
                setup.status = format!("Removed '{id}'.");
                setup.status_is_error = false;
            }
            state.set_toast(format!("Removed '{id}'."), ToastKind::Info);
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
                state.set_toast(format!("Model update failed: {err}"), ToastKind::Error);
                return;
            }
            state.cached_setup = Some(snapshot.clone());
            let desc = model_id.as_deref().unwrap_or("default");
            if let Some(Overlay::Setup(setup)) = state.overlay.as_mut() {
                setup.apply_snapshot(
                    snapshot,
                    &state.harness,
                    state.controls.current_model.as_deref(),
                );
                setup.status = format!("'{id}' default model: {desc}");
                setup.status_is_error = false;
            }
            state.set_toast(format!("'{id}' model: {desc}"), ToastKind::Success);
        }
    }
}

pub async fn apply_session_bg_result(
    result: SessionBgResult,
    active: &mut Option<ActiveSession>,
    bridge: &mut Option<LiveBridge>,
    pending_bridge: &mut Option<(String, String)>,
    store: &LocalEventStore,
    local_cwd: &Path,
    state: &mut TuiState,
) {
    match result {
        SessionBgResult::Started {
            op_id,
            outcome,
            notice,
        } => {
            state.finish_pending_op(op_id);
            match outcome {
                Ok(launched) => {
                    if let Some(old) = active.take() {
                        old.shutdown().await;
                    }
                    let started = finalize_active(launched, store, state).await;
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
                    state.set_toast(format!("Launch failed: {error}"), ToastKind::Error);
                    if active.is_none() {
                        let snapshot = load_setup_snapshot(store).await;
                        let mut setup = SetupScreen::from_snapshot(
                            snapshot,
                            true,
                            SetupStep::Harnesses,
                            "",
                            None,
                        );
                        setup.status = format!("Launch failed: {error}");
                        setup.status_is_error = true;
                        state.overlay = Some(Overlay::Setup(Box::new(setup)));
                    }
                }
            }
        }
        SessionBgResult::Switched {
            op_id,
            target,
            outcome,
            post_model,
        } => {
            state.finish_pending_op(op_id);
            match outcome {
                Ok(mut replacement) => {
                    if let Some(model_id) = post_model.as_deref() {
                        let _ = replacement.set_model(model_id).await;
                    }
                    if let Some(live) = active.as_mut() {
                        let old_orch = std::mem::take(&mut live.orch_session);
                        old_orch.shutdown().await;
                        state.controls = replacement.controls().clone();
                        let old = std::mem::replace(&mut live.session, replacement);
                        old.shutdown().await;
                        live.broker = acpc_core::approvals::DecisionBroker::new(
                            store.clone(),
                            live.logical_session_id,
                        );
                        state.harness = target.clone();
                        state.set_toast(format!("Switched to '{target}'."), ToastKind::Success);
                    } else {
                        replacement.shutdown().await;
                    }
                }
                Err(error) => {
                    state.set_toast(format!("Switch failed: {error}"), ToastKind::Error);
                }
            }
        }
    }
}
