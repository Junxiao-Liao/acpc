use crate::tui_app::setup_tiers_input::handle_tiers_step_key;

use acpc_core::TierMode;
use crossterm::event::{KeyCode, KeyEvent};

use crate::tui_app::input::{FusionApply, UiAction};
use crate::tui_app::overlay_state::{
    ModelPickerState, ModelPickerTarget, Overlay, SetupScreen, SetupStep, non_empty,
};
use crate::tui_app::setup_form_input::handle_models_step_key;
use crate::tui_app::state::TuiState;
use crate::tui_app::text_input::TextInput;

pub fn handle_setup_key(state: &mut TuiState, key: KeyEvent) -> UiAction {
    let Some(Overlay::Setup(mut setup)) = state.overlay.take() else {
        return UiAction::None;
    };

    if setup.pending_discard {
        match key.code {
            KeyCode::Enter => {
                return UiAction::None;
            }
            KeyCode::Esc => {
                setup.pending_discard = false;
                setup.status.clear();
                setup.status_is_error = false;
                state.overlay = Some(Overlay::Setup(setup));
                return UiAction::None;
            }
            _ => {
                state.overlay = Some(Overlay::Setup(setup));
                return UiAction::None;
            }
        }
    }

    if key.code == KeyCode::Esc {
        if setup.loading {
            return UiAction::None;
        }
        if state.cancel_pending_op() {
            state.overlay = Some(Overlay::Setup(setup));
            return UiAction::None;
        }
        if setup.tier_dropdown.take().is_some() {
            state.overlay = Some(Overlay::Setup(setup));
            return UiAction::None;
        }
        if setup.tiers_dirty() {
            setup.pending_discard = true;
            setup.status = "Discard unsaved changes? (Enter discard · Esc keep editing)".to_owned();
            setup.status_is_error = true;
            state.overlay = Some(Overlay::Setup(setup));
            return UiAction::None;
        }
        return UiAction::None;
    }

    if setup.loading {
        state.overlay = Some(Overlay::Setup(setup));
        return UiAction::None;
    }

    match key.code {
        KeyCode::Tab => {
            setup.tier_dropdown = None;
            setup.step = SetupStep::from_index((setup.step.index() + 1) % 2);
            state.overlay = Some(Overlay::Setup(setup));
            return UiAction::None;
        }
        KeyCode::BackTab => {
            setup.tier_dropdown = None;
            setup.step = SetupStep::from_index((setup.step.index() + 1) % 2);
            state.overlay = Some(Overlay::Setup(setup));
            return UiAction::None;
        }
        _ => {}
    }

    let mut open_picker: Option<ModelPickerState> = None;
    let action = match setup.step {
        SetupStep::Tiers => handle_tiers_step_key(&mut setup, key),
        SetupStep::Models => handle_models_step_key(&mut setup, key, &mut open_picker),
    };

    if let Some(mut picker) = open_picker {
        let probe = picker.loading.then(|| picker.harness_id.clone());
        let probe_model = picker.highlighted_model_id();
        if probe.is_some() {
            picker.probing_model = probe_model.clone();
        }
        picker.return_overlay = Some(Box::new(Overlay::Setup(setup)));
        state.overlay = Some(Overlay::ModelPicker(Box::new(picker)));
        return probe
            .map(|harness_id| UiAction::ProbeActiveHarnessForPicker {
                harness_id,
                model_id: probe_model,
            })
            .unwrap_or(UiAction::None);
    }
    state.overlay = Some(Overlay::Setup(setup));
    action
}

pub fn start_session_from_setup(setup: &SetupScreen) -> UiAction {
    let mut apply = build_fusion_apply(setup);
    apply.close_setup = true;
    UiAction::ApplyFusion(apply)
}

pub fn build_fusion_apply(setup: &SetupScreen) -> FusionApply {
    FusionApply {
        tier_mode: setup.tier_mode,
        lead_harness: setup.lead_harness.clone(),
        lead_model: non_empty(&setup.lead_model),
        lead_effort: non_empty(&setup.lead_effort),
        middle_harness: (setup.tier_mode == TierMode::ThreeTier)
            .then(|| setup.middle_harness.clone()),
        middle_model: (setup.tier_mode == TierMode::ThreeTier)
            .then(|| non_empty(&setup.middle_model))
            .flatten(),
        middle_effort: (setup.tier_mode == TierMode::ThreeTier)
            .then(|| non_empty(&setup.middle_effort))
            .flatten(),
        worker_harness: (setup.tier_mode != TierMode::Solo).then(|| setup.worker_harness.clone()),
        worker_model: (setup.tier_mode != TierMode::Solo)
            .then(|| non_empty(&setup.worker_model))
            .flatten(),
        worker_effort: (setup.tier_mode != TierMode::Solo)
            .then(|| non_empty(&setup.worker_effort))
            .flatten(),
        delegation_policy: setup.delegation_policy,
        allow_automated_workers: setup.tier_mode != TierMode::Solo,
        apply_to_session: true,
        close_setup: false,
    }
}

pub fn open_model_picker_for_setup_row(
    setup: &SetupScreen,
    row_index: usize,
) -> Option<ModelPickerState> {
    if row_index < setup.configured.len() {
        let (id, harness) = &setup.configured[row_index];
        let models = setup.harness_models.get(id).cloned().unwrap_or_default();
        let fallback_effort_options = setup
            .harness_effort_options
            .get(id)
            .cloned()
            .unwrap_or_default();
        let model_effort_options = setup
            .harness_model_effort_options
            .get(id)
            .cloned()
            .unwrap_or_default();
        let mut model_efforts = setup
            .harness_model_efforts
            .get(id)
            .cloned()
            .unwrap_or_default();
        if let (Some(model), Some(effort)) = (
            harness.default_model.as_ref(),
            setup.harness_current_effort.get(id),
        ) {
            model_efforts.insert(model.clone(), effort.clone());
        }
        let mut picker = ModelPickerState {
            title: format!("Default Model for '{id}'"),
            harness_id: id.clone(),
            models,
            current_model: harness.default_model.clone(),
            effort_options: fallback_effort_options.clone(),
            fallback_effort_options,
            model_effort_options,
            model_efforts,
            probing_model: None,
            effort_selected: 0,
            loading: false,
            query: TextInput::default(),
            selected: 0,
            scroll: 0,
            allow_save_default: false,
            target: ModelPickerTarget::HarnessDefault {
                harness_id_index: row_index,
            },
            return_overlay: None,
        };
        picker.sync_effort_to_highlighted();
        picker.loading = picker.models.is_empty()
            || picker.has_only_legacy_placeholder()
            || !picker.highlighted_model_probed();
        return Some(picker);
    }
    let tier_offset = row_index - setup.configured.len();
    let mut slots: Vec<(ModelPickerTarget, &str, &str, &str)> = vec![(
        ModelPickerTarget::SetupTierLead,
        "Lead Tier Model",
        &setup.lead_harness,
        &setup.lead_model,
    )];
    if setup.tier_mode == TierMode::ThreeTier {
        slots.push((
            ModelPickerTarget::SetupTierMiddle,
            "Middle Tier Model",
            &setup.middle_harness,
            &setup.middle_model,
        ));
    }
    if setup.tier_mode != TierMode::Solo {
        slots.push((
            ModelPickerTarget::SetupTierWorker,
            "Worker Tier Model",
            &setup.worker_harness,
            &setup.worker_model,
        ));
    }
    let (target, label, harness_id, current) = slots.get(tier_offset)?;
    let models = setup
        .harness_models
        .get(*harness_id)
        .cloned()
        .unwrap_or_default();
    let fallback_effort_options = setup
        .harness_effort_options
        .get(*harness_id)
        .cloned()
        .unwrap_or_default();
    let model_effort_options = setup
        .harness_model_effort_options
        .get(*harness_id)
        .cloned()
        .unwrap_or_default();
    let mut model_efforts = setup
        .harness_model_efforts
        .get(*harness_id)
        .cloned()
        .unwrap_or_default();
    let preferred_effort = match target {
        ModelPickerTarget::SetupTierLead => non_empty(&setup.lead_effort),
        ModelPickerTarget::SetupTierMiddle => non_empty(&setup.middle_effort),
        ModelPickerTarget::SetupTierWorker => non_empty(&setup.worker_effort),
        _ => None,
    }
    .or_else(|| setup.harness_current_effort.get(*harness_id).cloned());
    if let (Some(model), Some(effort)) = (non_empty(current), preferred_effort) {
        model_efforts.insert(model, effort);
    }
    let mut picker = ModelPickerState {
        title: format!("{label} ({harness_id})"),
        harness_id: (*harness_id).to_owned(),
        models,
        current_model: non_empty(current),
        effort_options: fallback_effort_options.clone(),
        fallback_effort_options,
        model_effort_options,
        model_efforts,
        probing_model: None,
        effort_selected: 0,
        loading: false,
        query: TextInput::default(),
        selected: 0,
        scroll: 0,
        allow_save_default: false,
        target: *target,
        return_overlay: None,
    };
    picker.sync_effort_to_highlighted();
    picker.loading = picker.models.is_empty()
        || picker.has_only_legacy_placeholder()
        || !picker.highlighted_model_probed();
    Some(picker)
}
