pub(crate) use super::bg_results_apply::apply_bg_result;
use acpc_core::DEFAULT_MODEL_EFFORT_KEY;

use rust_i18n::t;

use crate::strings::app;
use crate::tui_app::connect_state::ConnectScreen;
use crate::tui_app::overlay_state::format_cmd_line;

pub(super) fn cache_probe_effort(
    efforts: &mut std::collections::BTreeMap<String, String>,
    model_id: String,
    effort: String,
) {
    if model_id != DEFAULT_MODEL_EFFORT_KEY && efforts.contains_key(DEFAULT_MODEL_EFFORT_KEY) {
        return;
    }
    efforts.entry(model_id).or_insert(effort);
}

pub(super) fn cache_tier_preference(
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

pub(super) fn apply_probe_to_connect(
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
                connect
                    .harness_model_efforts
                    .entry(id.to_owned())
                    .or_default(),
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

pub(super) fn apply_probe_to_tiers(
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
                screen
                    .harness_model_efforts
                    .entry(id.to_owned())
                    .or_default(),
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
