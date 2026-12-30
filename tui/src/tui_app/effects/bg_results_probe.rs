use std::collections::BTreeMap;

use acpc_core::{DEFAULT_MODEL_EFFORT_KEY, Harness, HarnessProbeResult};
use acpc_protocol::capabilities::{SessionConfigChoice, SessionModel};
use rust_i18n::t;

use super::bg_results_setup::show_setup_status;
use crate::strings::app;
use crate::tui_app::background::{PendingOpKind, SetupSnapshot};
use crate::tui_app::connect_form_render::model_count_label;
use crate::tui_app::connect_state::ConnectScreen;
use crate::tui_app::overlay_state::{ModelPickerState, Overlay, SetupTab, format_cmd_line};
use crate::tui_app::state::{ToastKind, TuiState};
use crate::tui_app::tiers_state::TiersScreen;

struct ProbedHarness<'a> {
    label: &'a str,
    harness_id: Option<&'a str>,
    resolved: &'a Harness,
    result: &'a HarnessProbeResult,
}

impl ProbedHarness<'_> {
    fn status(&self) -> String {
        t!(
            app::PROBE_RESULT,
            label = self.label,
            summary = model_count_label(self.result.models.len())
        )
        .into_owned()
    }

    fn record_in(&self, caches: HarnessCaches<'_>) {
        if let Some(id) = self.harness_id {
            caches.record_probe(id, self.resolved, self.result);
        }
    }
}

struct HarnessCaches<'a> {
    harnesses: &'a mut [(String, Harness)],
    models: &'a mut BTreeMap<String, Vec<SessionModel>>,
    effort_options: &'a mut BTreeMap<String, Vec<SessionConfigChoice>>,
    model_effort_options: &'a mut BTreeMap<String, BTreeMap<String, Vec<SessionConfigChoice>>>,
    model_efforts: &'a mut BTreeMap<String, BTreeMap<String, String>>,
    current_effort: &'a mut BTreeMap<String, String>,
}

impl<'a> From<&'a mut SetupSnapshot> for HarnessCaches<'a> {
    fn from(snapshot: &'a mut SetupSnapshot) -> Self {
        Self {
            harnesses: &mut snapshot.harnesses,
            models: &mut snapshot.harness_models,
            effort_options: &mut snapshot.harness_effort_options,
            model_effort_options: &mut snapshot.harness_model_effort_options,
            model_efforts: &mut snapshot.harness_model_efforts,
            current_effort: &mut snapshot.harness_current_effort,
        }
    }
}

impl<'a> From<&'a mut ConnectScreen> for HarnessCaches<'a> {
    fn from(connect: &'a mut ConnectScreen) -> Self {
        Self {
            harnesses: &mut connect.configured,
            models: &mut connect.harness_models,
            effort_options: &mut connect.harness_effort_options,
            model_effort_options: &mut connect.harness_model_effort_options,
            model_efforts: &mut connect.harness_model_efforts,
            current_effort: &mut connect.harness_current_effort,
        }
    }
}

impl<'a> From<&'a mut TiersScreen> for HarnessCaches<'a> {
    fn from(screen: &'a mut TiersScreen) -> Self {
        Self {
            harnesses: &mut screen.configured,
            models: &mut screen.harness_models,
            effort_options: &mut screen.harness_effort_options,
            model_effort_options: &mut screen.harness_model_effort_options,
            model_efforts: &mut screen.harness_model_efforts,
            current_effort: &mut screen.harness_current_effort,
        }
    }
}

impl HarnessCaches<'_> {
    fn record_probe(self, id: &str, resolved: &Harness, result: &HarnessProbeResult) {
        if !result.models.is_empty() {
            self.models.insert(id.to_owned(), result.models.clone());
        }
        if !result.effort_options.is_empty() {
            self.effort_options
                .insert(id.to_owned(), result.effort_options.clone());
        }
        if let Some(model_id) = result.current_model.as_ref() {
            self.model_effort_options
                .entry(id.to_owned())
                .or_default()
                .insert(model_id.clone(), result.effort_options.clone());
        }
        if let Some(effort) = result.current_effort.as_ref() {
            cache_probe_effort(
                self.model_efforts.entry(id.to_owned()).or_default(),
                result,
                effort,
            );
            self.current_effort.insert(id.to_owned(), effort.clone());
        }
        if let Some((_, existing)) = self.harnesses.iter_mut().find(|(known, _)| known == id) {
            *existing = resolved.clone();
        }
    }
}

fn cache_probe_effort(
    efforts: &mut BTreeMap<String, String>,
    result: &HarnessProbeResult,
    effort: &str,
) {
    let model_id = result
        .current_model
        .as_deref()
        .unwrap_or(DEFAULT_MODEL_EFFORT_KEY);
    if model_id != DEFAULT_MODEL_EFFORT_KEY && efforts.contains_key(DEFAULT_MODEL_EFFORT_KEY) {
        return;
    }
    efforts
        .entry(model_id.to_owned())
        .or_insert_with(|| effort.to_owned());
}

pub(super) fn apply_harness_probed(
    state: &mut TuiState,
    label: &str,
    harness_id: Option<&str>,
    in_form: bool,
    outcome: Result<(Harness, HarnessProbeResult), String>,
) {
    match outcome {
        Ok((resolved, result)) => {
            let probed = ProbedHarness {
                label,
                harness_id,
                resolved: &resolved,
                result: &result,
            };
            show_probe_success(state, &probed, in_form);
        }
        Err(error) => show_probe_failure(state, label, harness_id, in_form, error),
    }
}

fn show_probe_success(state: &mut TuiState, probed: &ProbedHarness<'_>, in_form: bool) {
    if let Some(cached) = state.session.cached_setup.as_mut() {
        probed.record_in(cached.into());
    }
    match state.overlay.overlay.as_mut() {
        Some(Overlay::Setup(setup)) => match setup.active_tab {
            SetupTab::Harnesses => {
                probed.record_in((&mut setup.tiers).into());
                show_probe_on_connect(&mut setup.connect, probed, in_form);
            }
            SetupTab::Tiers => {
                probed.record_in((&mut setup.connect).into());
                probed.record_in((&mut setup.tiers).into());
                setup.tiers.status = probed.status();
                setup.tiers.status_is_error = false;
            }
        },
        Some(Overlay::ModelPicker(picker))
            if probed.harness_id == Some(picker.harness_id.as_str()) =>
        {
            show_probe_on_model_picker(picker, probed);
        }
        _ => state.set_toast(probed.status(), ToastKind::Success),
    }
}

fn show_probe_on_connect(connect: &mut ConnectScreen, probed: &ProbedHarness<'_>, in_form: bool) {
    probed.record_in((&mut *connect).into());
    let ProbedHarness {
        resolved, result, ..
    } = probed;
    if in_form && let Some(form) = connect.form.as_mut() {
        let resolved_cmd = format_cmd_line(&resolved.command, &resolved.args);
        if !resolved_cmd.is_empty() {
            form.fields.command_line.set_value(resolved_cmd);
        }
        form.status = result.models.is_empty().then(|| Ok(model_count_label(0)));
        if !result.models.is_empty() {
            form.probed_models.clone_from(&result.models);
        }
        form.probed_effort_options
            .clone_from(&result.effort_options);
        form.probed_current_effort
            .clone_from(&result.current_effort);
        form.probed_effort_model.clone_from(&result.current_model);
        if form.fields.default_effort.is_none() {
            form.fields
                .default_effort
                .clone_from(&result.current_effort);
        }
        return;
    }
    connect.status = probed.status();
    connect.status_is_error = false;
}

fn show_probe_on_model_picker(picker: &mut ModelPickerState, probed: &ProbedHarness<'_>) {
    let result = probed.result;
    if !result.models.is_empty() {
        replace_picker_models(picker, &result.models);
    }
    if !result.effort_options.is_empty() {
        picker
            .fallback_effort_options
            .clone_from(&result.effort_options);
    }
    if let Some(model_id) = result.current_model.as_ref() {
        picker
            .model_effort_options
            .insert(model_id.clone(), result.effort_options.clone());
    }
    if let Some(effort) = result.current_effort.as_deref() {
        cache_probe_effort(&mut picker.model_efforts, result, effort);
    }
    picker.probing_model = None;
    if let Some(Overlay::Setup(setup)) = picker.return_overlay.as_mut().map(Box::as_mut) {
        probed.record_in((&mut setup.tiers).into());
        show_probe_on_connect(&mut setup.connect, probed, false);
    }
    picker.sync_effort_to_highlighted();
    picker.loading = picker.probing_model.is_some();
}

fn replace_picker_models(picker: &mut ModelPickerState, models: &[SessionModel]) {
    let highlighted = picker.highlighted_model_id();
    picker.models.retain(|model| model.id.is_empty());
    picker.models.extend(models.iter().cloned());
    let Some(highlighted) = highlighted else {
        return;
    };
    let shown = picker.shown_models();
    let position = shown.iter().position(|model| model.id == highlighted);
    if let Some(position) = position {
        picker.selected = position;
    }
}

pub(super) fn stop_waiting_for_probe(state: &mut TuiState) {
    let probing = matches!(
        state.pending_op_kind(),
        Some(PendingOpKind::ProbingHarness(_))
    );
    if !probing && let Some(Overlay::ModelPicker(picker)) = state.overlay.overlay.as_mut() {
        picker.loading = false;
        picker.probing_model = None;
    }
}

fn show_probe_failure(
    state: &mut TuiState,
    label: &str,
    harness_id: Option<&str>,
    in_form: bool,
    error: String,
) {
    match state.overlay.overlay.as_mut() {
        Some(Overlay::Setup(setup)) => {
            if setup.active_tab == SetupTab::Harnesses
                && in_form
                && let Some(form) = setup.connect.form.as_mut()
            {
                form.status = Some(Err(error));
                return;
            }
        }
        Some(Overlay::ModelPicker(picker)) if harness_id == Some(picker.harness_id.as_str()) => {
            picker.loading = false;
            picker.probing_model = None;
        }
        _ => {}
    }
    show_setup_status(
        state,
        t!(app::PROBE_FAILED, label = label, error = error).into_owned(),
        ToastKind::Error,
    );
}
