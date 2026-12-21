use crate::tui_app::setup_tiers_input::open_tier_dropdown;
use acpc_core::{DelegationPolicy, TierMode};

use crate::tui_app::input::UiAction;
use crate::tui_app::overlay_state::{Overlay, SetupStep, TierRow};
use crate::tui_app::setup_input::{
    build_fusion_apply, open_model_picker_for_setup_row, start_session_from_setup,
};
use crate::tui_app::state::{RenderMetrics, TuiState};
use crate::tui_app::ui_chrome::HitTarget;

pub fn is_setup_target(target: &HitTarget) -> bool {
    matches!(
        target,
        HitTarget::SetupStep(_)
            | HitTarget::SetupStartSession
            | HitTarget::TierCard(_)
            | HitTarget::FusionRow(_)
            | HitTarget::TierDropdownOption(_)
            | HitTarget::FusionAction(_)
            | HitTarget::ModelSetupRow(_)
            | HitTarget::ModelSetupProbe(_)
    )
}

pub fn dispatch_setup_click(
    state: &mut TuiState,
    target: HitTarget,
    _is_double: bool,
    _metrics: &RenderMetrics,
    _col: u16,
) -> UiAction {
    match target {
        HitTarget::SetupStep(step_idx) => {
            if let Some(Overlay::Setup(setup)) = state.overlay.as_mut() {
                setup.tier_dropdown = None;
                setup.step = SetupStep::from_index(step_idx);
            }
            UiAction::None
        }
        HitTarget::SetupStartSession => {
            if let Some(Overlay::Setup(setup)) = state.overlay.take() {
                if setup.configured.is_empty() {
                    state.overlay = Some(Overlay::Setup(setup));
                    return UiAction::None;
                }
                if setup.first_run {
                    return start_session_from_setup(&setup);
                }
                if setup.tiers_dirty() {
                    let mut apply = build_fusion_apply(&setup);
                    apply.apply_to_session = false;
                    apply.close_setup = true;
                    state.overlay = Some(Overlay::Setup(setup));
                    return UiAction::ApplyFusion(apply);
                }
            }
            UiAction::None
        }
        HitTarget::TierCard(idx) => {
            if let Some(Overlay::Setup(setup)) = state.overlay.as_mut() {
                setup.tier_mode = match idx {
                    1 => TierMode::TwoTier,
                    2 => TierMode::ThreeTier,
                    _ => TierMode::Solo,
                };
                setup.tier_focused = 0;
                setup.tier_dropdown = None;
                setup.clamp_selections();
            }
            UiAction::None
        }
        HitTarget::FusionRow(idx) => {
            if let Some(Overlay::Setup(setup)) = state.overlay.as_mut() {
                setup.tier_focused = idx;
                let rows = setup.tier_rows();
                if let Some(row) = rows.get(idx).copied() {
                    match row {
                        TierRow::LeadHarness | TierRow::MiddleHarness | TierRow::WorkerHarness => {
                            if setup.tier_dropdown.is_some_and(|dd| dd.row == row) {
                                setup.tier_dropdown = None;
                            } else {
                                open_tier_dropdown(setup, row);
                            }
                        }
                        TierRow::DelegationPolicy => {
                            setup.delegation_policy = match setup.delegation_policy {
                                DelegationPolicy::Flexible => DelegationPolicy::Coordinator,
                                DelegationPolicy::Coordinator => DelegationPolicy::Flexible,
                            };
                            setup.tier_dropdown = None;
                        }
                        _ => {
                            setup.tier_dropdown = None;
                        }
                    }
                }
            }
            UiAction::None
        }
        HitTarget::TierDropdownOption(idx) => {
            if let Some(Overlay::Setup(setup)) = state.overlay.as_mut()
                && let Some(dd) = setup.tier_dropdown.take()
                && let Some((id, _)) = setup.configured.get(idx)
            {
                let chosen = id.clone();
                setup.set_harness_for_tier_row(dd.row, chosen);
            }
            UiAction::None
        }
        HitTarget::FusionAction(kind) => {
            if let Some(Overlay::Setup(mut setup)) = state.overlay.take() {
                setup.tier_dropdown = None;
                let mut apply = build_fusion_apply(&setup);
                apply.apply_to_session = kind == "session";
                let action = UiAction::ApplyFusion(apply);
                state.overlay = Some(Overlay::Setup(setup));
                return action;
            }
            UiAction::None
        }
        HitTarget::ModelSetupRow(idx) => {
            if let Some(Overlay::Setup(mut setup)) = state.overlay.take() {
                setup.model_selected = idx;
                if let Some(mut picker) = open_model_picker_for_setup_row(&setup, idx) {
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
            }
            UiAction::None
        }
        HitTarget::ModelSetupProbe(idx) => {
            if let Some(Overlay::Setup(setup)) = state.overlay.as_ref()
                && let Some((id, harness)) = setup.configured.get(idx)
            {
                return UiAction::ProbeHarness {
                    label: id.clone(),
                    harness_id: Some(id.clone()),
                    harness: harness.clone(),
                    in_form: false,
                };
            }
            UiAction::None
        }
        _ => UiAction::None,
    }
}
