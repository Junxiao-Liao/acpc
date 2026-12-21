use acpc_protocol::capabilities::filter_models;

use crate::tui_app::background::{BgResult, FusionOutcome};
use crate::tui_app::connect_state::ConnectScreen;
use crate::tui_app::overlay_state::{Overlay, format_cmd_line};
use crate::tui_app::state::{ToastKind, TuiState};

fn apply_probe_to_connect(
    connect: &mut ConnectScreen,
    harness_id: Option<&str>,
    resolved: &acpc_core::Harness,
    result: &acpc_core::HarnessProbeResult,
    in_form: bool,
    summary: &str,
    label: &str,
) -> bool {
    if let Some(id) = harness_id {
        if !result.models.is_empty() {
            connect
                .harness_models
                .insert(id.to_owned(), result.models.clone());
        }
        if !result.effort_options.is_empty() {
            connect
                .harness_effort_options
                .insert(id.to_owned(), result.effort_options.clone());
        }
        if let Some(model_id) = result.current_model.as_ref() {
            connect
                .harness_model_effort_options
                .entry(id.to_owned())
                .or_default()
                .insert(model_id.clone(), result.effort_options.clone());
            if let Some(effort) = result.current_effort.clone() {
                connect
                    .harness_model_efforts
                    .entry(id.to_owned())
                    .or_default()
                    .entry(model_id.clone())
                    .or_insert_with(|| effort.clone());
                connect.harness_current_effort.insert(id.to_owned(), effort);
            }
        }
        if let Some((_, existing)) = connect.configured.iter_mut().find(|(hid, _)| hid == id) {
            *existing = resolved.clone();
        }
    }
    if in_form && let Some(form) = connect.form.as_mut() {
        let resolved_cmd = format_cmd_line(&resolved.command, &resolved.args);
        if !resolved_cmd.is_empty() {
            form.command_line.set_value(resolved_cmd);
        }
        form.probe_status = Some(Ok(summary.to_owned()));
        if !result.models.is_empty() {
            form.probed_models = result.models.clone();
        }
        form.probed_effort_options = result.effort_options.clone();
        form.probed_current_effort = result.current_effort.clone();
        form.probed_effort_model = result.current_model.clone();
        if form.default_effort.is_none() {
            form.default_effort = result.current_effort.clone();
        }
        return true;
    }
    connect.status = format!("Probe '{label}': {summary}");
    connect.status_is_error = false;
    false
}

pub fn apply_bg_result(result: BgResult, state: &mut TuiState) {
    match result {
        BgResult::FileIndexLoaded { outcome } => {
            state.file_index_loading = false;
            if let Ok(entries) = outcome {
                state.file_index = Some(std::sync::Arc::new(entries));
                state.file_index_loaded_at = Some(std::time::Instant::now());
            }
        }
        BgResult::RegistrySynced { op_id, outcome } => {
            if !state.finish_pending_op(op_id) {
                return;
            }
            match outcome {
                Ok((catalog, snapshot)) => {
                    let count = catalog.agents.len();
                    state.cached_setup = Some(snapshot.clone());
                    let mut handled = true;
                    if let Some(Overlay::Connect(connect)) = state.overlay.as_mut() {
                        let load_error = snapshot.load_error.clone();
                        connect.apply_snapshot(snapshot);
                        if let Some(error) = load_error {
                            connect.status = format!("Client data load failed: {error}");
                            connect.status_is_error = true;
                        } else {
                            connect.status = format!("Synced {count} agent(s).");
                            connect.status_is_error = false;
                        }
                    } else if let Some(Overlay::Setup(setup)) = state.overlay.as_mut() {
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
                    } else {
                        handled = false;
                    }
                    if !handled {
                        state.set_toast(format!("Synced {count} agent(s)."), ToastKind::Success);
                    }
                }
                Err(error) => {
                    let mut handled = true;
                    if let Some(Overlay::Connect(connect)) = state.overlay.as_mut() {
                        connect.status = format!("Registry sync failed: {error}");
                        connect.status_is_error = true;
                    } else if let Some(Overlay::Setup(setup)) = state.overlay.as_mut() {
                        setup.status = format!("Registry sync failed: {error}");
                        setup.status_is_error = true;
                    } else {
                        handled = false;
                    }
                    if !handled {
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
                        if !result.effort_options.is_empty() {
                            cached
                                .harness_effort_options
                                .insert(id.to_owned(), result.effort_options.clone());
                        }
                        if let Some(model_id) = result.current_model.as_ref() {
                            cached
                                .harness_model_effort_options
                                .entry(id.to_owned())
                                .or_default()
                                .insert(model_id.clone(), result.effort_options.clone());
                            if let Some(effort) = result.current_effort.clone() {
                                cached
                                    .harness_model_efforts
                                    .entry(id.to_owned())
                                    .or_default()
                                    .entry(model_id.clone())
                                    .or_insert_with(|| effort.clone());
                                cached.harness_current_effort.insert(id.to_owned(), effort);
                            }
                        }
                        if let Some((_, existing)) =
                            cached.harnesses.iter_mut().find(|(hid, _)| hid == id)
                        {
                            *existing = resolved.clone();
                        }
                    }
                    let mut overlay_handled = false;
                    if let Some(Overlay::Connect(connect)) = state.overlay.as_mut() {
                        overlay_handled = true;
                        if apply_probe_to_connect(
                            connect,
                            harness_id.as_deref(),
                            &resolved,
                            &result,
                            in_form,
                            &summary,
                            &label,
                        ) {
                            return;
                        }
                    } else if let Some(Overlay::Setup(setup)) = state.overlay.as_mut() {
                        overlay_handled = true;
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
                        setup.status = format!("Probe '{label}': {summary}");
                        setup.status_is_error = false;
                    } else if let Some(Overlay::ModelPicker(picker)) = state.overlay.as_mut()
                        && harness_id.as_deref() == Some(picker.harness_id.as_str())
                    {
                        overlay_handled = true;
                        let highlighted = picker.highlighted_model_id();
                        if !result.models.is_empty() {
                            picker.models = result.models.clone();
                            if let Some(highlighted) = highlighted {
                                let filtered = filter_models(
                                    &picker.models,
                                    picker.current_model.as_deref(),
                                    picker.query.value(),
                                );
                                if let Some(position) = filtered
                                    .matches
                                    .iter()
                                    .position(|model| model.id == highlighted)
                                {
                                    picker.selected = position;
                                }
                            }
                        }
                        if !result.effort_options.is_empty() {
                            picker.fallback_effort_options = result.effort_options.clone();
                        }
                        if let Some(model_id) = result.current_model.as_ref() {
                            picker
                                .model_effort_options
                                .insert(model_id.clone(), result.effort_options.clone());
                            if let Some(effort) = result.current_effort.clone() {
                                picker
                                    .model_efforts
                                    .entry(model_id.clone())
                                    .or_insert(effort);
                            }
                        }
                        picker.probing_model = None;
                        if let Some(return_overlay) = picker.return_overlay.as_mut() {
                            match return_overlay.as_mut() {
                                Overlay::Connect(connect) => {
                                    apply_probe_to_connect(
                                        connect,
                                        harness_id.as_deref(),
                                        &resolved,
                                        &result,
                                        false,
                                        &summary,
                                        &label,
                                    );
                                }
                                Overlay::Setup(setup) => {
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
                                }
                                _ => {}
                            }
                        }
                        picker.sync_effort_to_highlighted();
                        picker.loading = picker.probing_model.is_some();
                    }
                    if !overlay_handled {
                        state.set_toast(format!("Probe '{label}': {summary}"), ToastKind::Success);
                    }
                }
                Err(error) => {
                    let mut overlay_handled = false;
                    if let Some(Overlay::Connect(connect)) = state.overlay.as_mut() {
                        overlay_handled = true;
                        if in_form && let Some(form) = connect.form.as_mut() {
                            form.probe_status = Some(Err(error.clone()));
                            return;
                        }
                        connect.status = format!("Probe '{label}' failed: {error}");
                        connect.status_is_error = true;
                    } else if let Some(Overlay::Setup(setup)) = state.overlay.as_mut() {
                        overlay_handled = true;
                        setup.status = format!("Probe '{label}' failed: {error}");
                        setup.status_is_error = true;
                    }
                    if let Some(Overlay::ModelPicker(picker)) = state.overlay.as_mut()
                        && harness_id.as_deref() == Some(picker.harness_id.as_str())
                    {
                        picker.loading = false;
                        picker.probing_model = None;
                    }
                    if !overlay_handled {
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
                Some(Overlay::Connect(connect)) => {
                    let load_error = snapshot.load_error.clone();
                    connect.apply_snapshot(snapshot);
                    if let Some(error) = load_error {
                        connect.status = format!("Client data load failed: {error}");
                        connect.status_is_error = true;
                    }
                }
                Some(Overlay::Setup(setup)) => {
                    let load_error = snapshot.load_error.clone();
                    setup.apply_snapshot(snapshot, &active_harness, active_model.as_deref());
                    if let Some(error) = load_error {
                        setup.status = format!("Setup data load failed: {error}");
                        setup.status_is_error = true;
                    }
                }
                Some(Overlay::ModelPicker(picker)) => {
                    match picker.return_overlay.as_mut().map(Box::as_mut) {
                        Some(Overlay::Connect(connect)) => {
                            connect.apply_snapshot(snapshot);
                        }
                        Some(Overlay::Setup(setup)) => {
                            setup.apply_snapshot(
                                snapshot,
                                &active_harness,
                                active_model.as_deref(),
                            );
                        }
                        _ => {}
                    }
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
        BgResult::FusionApplied { op_id, outcome } => {
            if !state.finish_pending_op(op_id) {
                return;
            }
            let outcome = match outcome {
                Ok(outcome) => outcome,
                Err(error) => {
                    if let Some(Overlay::Setup(setup)) = state.overlay.as_mut() {
                        setup.status = format!("Tier update failed: {error}");
                        setup.status_is_error = true;
                    } else {
                        state.set_toast(format!("Tier update failed: {error}"), ToastKind::Error);
                    }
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
            }
            let has_live = controls.is_some();
            if let Some(controls) = controls {
                state.controls = controls;
            }
            if let Some(target) = switched_to.clone() {
                state.harness = target;
                state.clear_worker_tree();
            } else if !has_live
                && !apply.lead_harness.is_empty()
                && (apply.apply_to_session || !state.session_connected)
            {
                state.harness = apply.lead_harness.clone();
                state.controls.current_model = apply.lead_model.clone();
            }
            crate::tui_app::overlay_state::mark_setup_saved(state, &apply);
            if let Some(error) = model_error {
                let message = match switched_to {
                    Some(target) => format!("Switched to {target}; model update failed: {error}"),
                    None => format!("Tier model update failed: {error}"),
                };
                if let Some(Overlay::Setup(setup)) = state.overlay.as_mut() {
                    setup.status = message;
                    setup.status_is_error = true;
                } else {
                    state.set_toast(message, ToastKind::Error);
                }
                return;
            }
            let message = match (switched_to, has_live) {
                (Some(target), _) => format!("Switched to {target}."),
                _ if !apply.apply_to_session => "Saved.".to_owned(),
                _ => format!("Tiers: {}", state.tier_summary()),
            };
            if apply.close_setup && matches!(state.overlay.as_ref(), Some(Overlay::Setup(_))) {
                state.overlay = None;
                state.set_toast(message, ToastKind::Success);
            } else if let Some(Overlay::Setup(setup)) = state.overlay.as_mut() {
                setup.status = message;
                setup.status_is_error = false;
            } else {
                state.set_toast(message, ToastKind::Success);
            }
        }
        BgResult::HarnessSaved {
            op_id,
            id,
            snapshot,
            note,
            error,
        } => crate::tui_app::bg_results_harness::apply_harness_saved(
            state, op_id, id, snapshot, note, error,
        ),
        BgResult::HarnessDeleted {
            op_id,
            id,
            snapshot,
            error,
        } => crate::tui_app::bg_results_harness::apply_harness_deleted(
            state, op_id, id, snapshot, error,
        ),
        BgResult::HarnessModelUpdated {
            op_id,
            id,
            model_id,
            snapshot,
            error,
        } => crate::tui_app::bg_results_harness::apply_harness_model_updated(
            state, op_id, id, model_id, snapshot, error,
        ),
    }
}
