use acpc_core::DEFAULT_MODEL_EFFORT_KEY;
use acpc_protocol::capabilities::filter_models;

use rust_i18n::t;

use crate::strings::{app, connect, tiers};
use crate::tui_app::background::{BgResult, FusionOutcome};
use crate::tui_app::connect_state::ConnectScreen;
use crate::tui_app::overlay_state::{Overlay, format_cmd_line};
use crate::tui_app::state::{ToastKind, TuiState};

fn cache_probe_effort(
    efforts: &mut std::collections::BTreeMap<String, String>,
    model_id: String,
    effort: String,
) {
    if model_id != DEFAULT_MODEL_EFFORT_KEY && efforts.contains_key(DEFAULT_MODEL_EFFORT_KEY) {
        return;
    }
    efforts.entry(model_id).or_insert(effort);
}

fn cache_tier_preference(
    snapshot: &mut crate::tui_app::background::SetupSnapshot,
    tier: acpc_protocol::orchestration::Tier,
    harness: &str,
    model: Option<String>,
    effort: Option<String>,
) {
    if harness.is_empty() {
        return;
    }
    let effort = effort.filter(|value| !value.trim().is_empty());
    let entry = snapshot
        .tier_preferences
        .entry((tier, harness.to_owned()))
        .or_default();
    let changed = entry.model_id != model || entry.effort != effort;
    entry.model_id = model;
    entry.effort = effort;
    if changed {
        entry.revision += 1;
    }
}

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
        }
        if let Some(effort) = result.current_effort.clone() {
            let model_id = result
                .current_model
                .clone()
                .unwrap_or_else(|| DEFAULT_MODEL_EFFORT_KEY.to_owned());
            cache_probe_effort(
                connect.harness_model_efforts.entry(id.to_owned()).or_default(),
                model_id,
                effort.clone(),
            );
            connect.harness_current_effort.insert(id.to_owned(), effort);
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
    connect.status = t!(app::PROBE_RESULT, label = label, summary = summary).into_owned();
    connect.status_is_error = false;
    false
}

fn apply_probe_to_tiers(
    screen: &mut crate::tui_app::tiers_state::TiersScreen,
    harness_id: Option<&str>,
    resolved: &acpc_core::Harness,
    result: &acpc_core::HarnessProbeResult,
) {
    if let Some(id) = harness_id {
        if !result.models.is_empty() {
            screen
                .harness_models
                .insert(id.to_owned(), result.models.clone());
        }
        if !result.effort_options.is_empty() {
            screen
                .harness_effort_options
                .insert(id.to_owned(), result.effort_options.clone());
        }
        if let Some(model_id) = result.current_model.as_ref() {
            screen
                .harness_model_effort_options
                .entry(id.to_owned())
                .or_default()
                .insert(model_id.clone(), result.effort_options.clone());
        }
        if let Some(effort) = result.current_effort.clone() {
            let model_id = result
                .current_model
                .clone()
                .unwrap_or_else(|| DEFAULT_MODEL_EFFORT_KEY.to_owned());
            cache_probe_effort(
                screen.harness_model_efforts.entry(id.to_owned()).or_default(),
                model_id,
                effort.clone(),
            );
            screen.harness_current_effort.insert(id.to_owned(), effort);
        }
        if let Some((_, existing)) = screen.configured.iter_mut().find(|(hid, _)| hid == id) {
            *existing = resolved.clone();
        }
    }
}

pub fn apply_bg_result(result: BgResult, state: &mut TuiState) {
    match result {
        BgResult::FileIndexLoaded { scan_id, outcome } => {
            if scan_id != state.composer.file_scan_generation {
                return;
            }
            state.composer.file_index_loading = false;
            state.composer.file_scan_cancel = None;
            state.composer.file_index_loaded_at = Some(std::time::Instant::now());
            if let Ok(index) = outcome {
                state.composer.file_index = Some(std::sync::Arc::new(index));
            }
        }
        BgResult::RegistrySynced { op_id, outcome } => {
            if !state.finish_pending_op(op_id) {
                return;
            }
            match outcome {
                Ok((catalog, snapshot)) => {
                    let count = catalog.agents.len();
                    state.session.cached_setup = Some(snapshot.clone());
                    let mut handled = true;
                    if let Some(Overlay::Connect(connect)) = state.overlay.overlay.as_mut() {
                        let load_error = snapshot.load_error.clone();
                        connect.apply_snapshot(snapshot);
                        if let Some(error) = load_error {
                            connect.status =
                                t!(connect::DATA_LOAD_FAILED, error = error).into_owned();
                            connect.status_is_error = true;
                        } else {
                            connect.status = t!(app::SYNCED_AGENTS, count = count).into_owned();
                            connect.status_is_error = false;
                        }
                    } else if let Some(Overlay::Tiers(screen)) = state.overlay.overlay.as_mut() {
                        let load_error = snapshot.load_error.clone();
                        screen.apply_snapshot(snapshot, &state.session.harness);
                        if let Some(error) = load_error {
                            screen.status =
                                t!(tiers::CONFIG_LOAD_FAILED, error = error).into_owned();
                            screen.status_is_error = true;
                        } else {
                            screen.status = t!(app::SYNCED_AGENTS, count = count).into_owned();
                            screen.status_is_error = false;
                        }
                    } else {
                        handled = false;
                    }
                    if !handled {
                        state.set_toast(
                            t!(app::SYNCED_AGENTS, count = count).into_owned(),
                            ToastKind::Success,
                        );
                    }
                }
                Err(error) => {
                    let mut handled = true;
                    if let Some(Overlay::Connect(connect)) = state.overlay.overlay.as_mut() {
                        connect.status = t!(app::REGISTRY_SYNC_FAILED, error = error).into_owned();
                        connect.status_is_error = true;
                    } else if let Some(Overlay::Tiers(screen)) = state.overlay.overlay.as_mut() {
                        screen.status = t!(app::REGISTRY_SYNC_FAILED, error = error).into_owned();
                        screen.status_is_error = true;
                    } else {
                        handled = false;
                    }
                    if !handled {
                        state.set_toast(
                            t!(app::REGISTRY_SYNC_FAILED, error = error).into_owned(),
                            ToastKind::Error,
                        );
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
                        && let Some(cached) = state.session.cached_setup.as_mut()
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
                        }
                        if let Some(effort) = result.current_effort.clone() {
                            let model_id = result
                                .current_model
                                .clone()
                                .unwrap_or_else(|| DEFAULT_MODEL_EFFORT_KEY.to_owned());
                            cache_probe_effort(
                                cached.harness_model_efforts.entry(id.to_owned()).or_default(),
                                model_id,
                                effort.clone(),
                            );
                            cached.harness_current_effort.insert(id.to_owned(), effort);
                        }
                        if let Some((_, existing)) =
                            cached.harnesses.iter_mut().find(|(hid, _)| hid == id)
                        {
                            *existing = resolved.clone();
                        }
                    }
                    let mut overlay_handled = false;
                    if let Some(Overlay::Connect(connect)) = state.overlay.overlay.as_mut() {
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
                    } else if let Some(Overlay::Tiers(screen)) = state.overlay.overlay.as_mut() {
                        overlay_handled = true;
                        apply_probe_to_tiers(screen, harness_id.as_deref(), &resolved, &result);
                        screen.status =
                            t!(app::PROBE_RESULT, label = label, summary = summary).into_owned();
                        screen.status_is_error = false;
                    } else if let Some(Overlay::ModelPicker(picker)) = state.overlay.overlay.as_mut()
                        && harness_id.as_deref() == Some(picker.harness_id.as_str())
                    {
                        overlay_handled = true;
                        let highlighted = picker.highlighted_model_id();
                        if !result.models.is_empty() {
                            let mut preserved: Vec<_> = picker
                                .models
                                .iter()
                                .filter(|model| model.id.is_empty())
                                .cloned()
                                .collect();
                            preserved.extend(result.models.iter().cloned());
                            picker.models = preserved;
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
                        }
                        if let Some(effort) = result.current_effort.clone() {
                            let model_id = result
                                .current_model
                                .clone()
                                .unwrap_or_else(|| DEFAULT_MODEL_EFFORT_KEY.to_owned());
                            cache_probe_effort(&mut picker.model_efforts, model_id, effort);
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
                                Overlay::Tiers(screen) => {
                                    apply_probe_to_tiers(
                                        screen,
                                        harness_id.as_deref(),
                                        &resolved,
                                        &result,
                                    );
                                }
                                _ => {}
                            }
                        }
                        picker.sync_effort_to_highlighted();
                        picker.loading = picker.probing_model.is_some();
                    }
                    if !overlay_handled {
                        state.set_toast(
                            t!(app::PROBE_RESULT, label = label, summary = summary).into_owned(),
                            ToastKind::Success,
                        );
                    }
                }
                Err(error) => {
                    let mut overlay_handled = false;
                    if let Some(Overlay::Connect(connect)) = state.overlay.overlay.as_mut() {
                        overlay_handled = true;
                        if in_form && let Some(form) = connect.form.as_mut() {
                            form.probe_status = Some(Err(error.clone()));
                            return;
                        }
                        connect.status =
                            t!(app::PROBE_FAILED, label = label, error = error).into_owned();
                        connect.status_is_error = true;
                    } else if let Some(Overlay::Tiers(screen)) = state.overlay.overlay.as_mut() {
                        overlay_handled = true;
                        screen.status =
                            t!(app::PROBE_FAILED, label = label, error = error).into_owned();
                        screen.status_is_error = true;
                    }
                    if let Some(Overlay::ModelPicker(picker)) = state.overlay.overlay.as_mut()
                        && harness_id.as_deref() == Some(picker.harness_id.as_str())
                    {
                        picker.loading = false;
                        picker.probing_model = None;
                    }
                    if !overlay_handled {
                        state.set_toast(
                            t!(app::PROBE_FAILED, label = label, error = error).into_owned(),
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
            state.session.cached_setup = Some(snapshot.clone());
            let active_harness = state.session.harness.clone();
            match state.overlay.overlay.as_mut() {
                Some(Overlay::Connect(connect)) => {
                    let load_error = snapshot.load_error.clone();
                    connect.apply_snapshot(snapshot);
                    if let Some(error) = load_error {
                        connect.status = t!(connect::DATA_LOAD_FAILED, error = error).into_owned();
                        connect.status_is_error = true;
                    }
                }
                Some(Overlay::Tiers(screen)) => {
                    let load_error = snapshot.load_error.clone();
                    screen.apply_snapshot(snapshot, &active_harness);
                    if let Some(error) = load_error {
                        screen.status = t!(tiers::CONFIG_LOAD_FAILED, error = error).into_owned();
                        screen.status_is_error = true;
                    }
                }
                Some(Overlay::ModelPicker(picker)) => {
                    match picker.return_overlay.as_mut().map(Box::as_mut) {
                        Some(Overlay::Connect(connect)) => {
                            connect.apply_snapshot(snapshot);
                        }
                        Some(Overlay::Tiers(screen)) => {
                            screen.apply_snapshot(snapshot, &active_harness);
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
        }
        BgResult::SessionsLoaded { sessions } => match sessions {
            Ok(sessions) => {
                state.session.cached_sessions = sessions.clone();
                if let Some(Overlay::Sessions {
                    sessions: shown,
                    selected,
                    ..
                }) = state.overlay.overlay.as_mut()
                {
                    *shown = sessions;
                    *selected = (*selected).min(shown.len().saturating_sub(1));
                }
            }
            Err(error) => {
                state.set_toast(
                    t!(app::RECENT_SESSIONS_LOAD_FAILED, error = error).into_owned(),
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
                    if let Some(Overlay::Tiers(screen)) = state.overlay.overlay.as_mut() {
                        screen.status = t!(app::TIER_UPDATE_FAILED, error = error).into_owned();
                        screen.status_is_error = true;
                    } else {
                        state.set_toast(
                            t!(app::TIER_UPDATE_FAILED, error = error).into_owned(),
                            ToastKind::Error,
                        );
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
                && let Some(cached) = state.session.cached_setup.as_mut()
            {
                cached.settings = settings;
            }
            if let Some(cached) = state.session.cached_setup.as_mut() {
                cache_tier_preference(
                    cached,
                    acpc_protocol::orchestration::Tier::Lead,
                    &apply.lead_harness,
                    apply.lead_model.clone(),
                    apply.lead_effort.clone(),
                );
                if let Some(harness) = apply.middle_harness.as_deref() {
                    cache_tier_preference(
                        cached,
                        acpc_protocol::orchestration::Tier::Middle,
                        harness,
                        apply.middle_model.clone(),
                        apply.middle_effort.clone(),
                    );
                }
                if let Some(harness) = apply.worker_harness.as_deref() {
                    cache_tier_preference(
                        cached,
                        acpc_protocol::orchestration::Tier::Worker,
                        harness,
                        apply.worker_model.clone(),
                        apply.worker_effort.clone(),
                    );
                }
            }
            let orchestration_changed = state.session.orchestration != orchestration;
            state.session.orchestration = orchestration;
            if orchestration_changed {
                state.clear_worker_tree();
            }
            let has_live = controls.is_some();
            if let Some(controls) = controls {
                state.session.controls = controls;
            }
            if let Some(target) = switched_to.clone() {
                state.session.harness = target;
                state.clear_worker_tree();
            } else if !has_live
                && !apply.lead_harness.is_empty()
                && (apply.apply_to_session || !state.session.session_connected)
            {
                state.session.harness = apply.lead_harness.clone();
                state.session.controls.current_model = apply.lead_model.clone();
            }
            crate::tui_app::tiers_state::mark_tiers_saved(state, &apply);
            if let Some(error) = model_error {
                let message = match switched_to {
                    Some(target) => {
                        t!(app::SWITCHED_MODEL_FAILED, target = target, error = error).into_owned()
                    }
                    None => t!(app::TIER_MODEL_UPDATE_FAILED, error = error).into_owned(),
                };
                if let Some(Overlay::Tiers(screen)) = state.overlay.overlay.as_mut() {
                    screen.status = message;
                    screen.status_is_error = true;
                } else {
                    state.set_toast(message, ToastKind::Error);
                }
                return;
            }
            let message = match switched_to {
                Some(target) => t!(app::SWITCHED_TO, target = target).into_owned(),
                None => t!(app::TIERS_UPDATED).into_owned(),
            };
            if matches!(state.overlay.overlay.as_ref(), Some(Overlay::Tiers(_))) {
                state.overlay.overlay = None;
            }
            state.set_toast(message, ToastKind::Success);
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
    }
}
