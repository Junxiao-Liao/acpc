use acpc_protocol::capabilities::filter_models;

use crate::tui_app::background::{BgResult, FusionOutcome};
use crate::tui_app::overlay_state::{Overlay, format_cmd_line};
use crate::tui_app::state::{ToastKind, TuiState};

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
                    if let Some(Overlay::Setup(setup)) = state.overlay.as_mut() {
                        if let Some(id) = harness_id.as_deref() {
                            if !result.models.is_empty() {
                                setup
                                    .harness_models
                                    .insert(id.to_owned(), result.models.clone());
                            }
                            if !result.effort_options.is_empty() {
                                setup
                                    .harness_effort_options
                                    .insert(id.to_owned(), result.effort_options.clone());
                            }
                            if let Some(model_id) = result.current_model.as_ref() {
                                setup
                                    .harness_model_effort_options
                                    .entry(id.to_owned())
                                    .or_default()
                                    .insert(model_id.clone(), result.effort_options.clone());
                                if let Some(effort) = result.current_effort.clone() {
                                    setup
                                        .harness_model_efforts
                                        .entry(id.to_owned())
                                        .or_default()
                                        .entry(model_id.clone())
                                        .or_insert_with(|| effort.clone());
                                    setup.harness_current_effort.insert(id.to_owned(), effort);
                                }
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
                            form.probed_effort_options = result.effort_options.clone();
                            form.probed_current_effort = result.current_effort.clone();
                            form.probed_effort_model = result.current_model.clone();
                            if form.default_effort.is_none() {
                                form.default_effort = result.current_effort.clone();
                            }
                            return;
                        }
                        setup.status = format!("Probe '{label}': {summary}");
                        setup.status_is_error = false;
                    } else if let Some(Overlay::ModelPicker(picker)) = state.overlay.as_mut()
                        && harness_id.as_deref() == Some(picker.harness_id.as_str())
                    {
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
                            if picker.probing_model.as_ref() == Some(model_id)
                                || picker.probing_model.is_none()
                            {
                                picker.probing_model = None;
                            }
                        } else {
                            picker.probing_model = None;
                        }
                        if let (Some(id), Some(setup)) =
                            (harness_id.as_deref(), picker.return_to_setup.as_mut())
                        {
                            if !result.models.is_empty() {
                                setup
                                    .harness_models
                                    .insert(id.to_owned(), result.models.clone());
                            }
                            if !result.effort_options.is_empty() {
                                setup
                                    .harness_effort_options
                                    .insert(id.to_owned(), result.effort_options.clone());
                            }
                            if let Some(model_id) = result.current_model.as_ref() {
                                setup
                                    .harness_model_effort_options
                                    .entry(id.to_owned())
                                    .or_default()
                                    .insert(model_id.clone(), result.effort_options.clone());
                                if let Some(effort) = result.current_effort.clone() {
                                    setup
                                        .harness_model_efforts
                                        .entry(id.to_owned())
                                        .or_default()
                                        .entry(model_id.clone())
                                        .or_insert_with(|| effort.clone());
                                    setup.harness_current_effort.insert(id.to_owned(), effort);
                                }
                            }
                            if let Some((_, existing)) =
                                setup.configured.iter_mut().find(|(hid, _)| hid == id)
                            {
                                *existing = resolved.clone();
                            }
                        }
                        picker.sync_effort_to_highlighted();
                        picker.loading = picker.probing_model.is_some();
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
                    if let Some(Overlay::ModelPicker(picker)) = state.overlay.as_mut()
                        && harness_id.as_deref() == Some(picker.harness_id.as_str())
                    {
                        picker.loading = false;
                        picker.probing_model = None;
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
                        "Viewing saved history; type to resume the session and send.",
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
            if apply.close_setup
                && matches!(state.overlay.as_ref(), Some(Overlay::Setup(setup)) if setup.form.is_none() && setup.pending_consent.is_none())
            {
                state.overlay = None;
                state.set_toast(message, ToastKind::Success);
            } else if let Some(Overlay::Setup(setup)) = state.overlay.as_mut() {
                setup.status = message;
                setup.status_is_error = false;
            } else {
                state.set_toast(message, ToastKind::Success);
            }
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
