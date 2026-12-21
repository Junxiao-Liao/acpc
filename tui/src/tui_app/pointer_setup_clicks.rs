use std::collections::BTreeMap;

use crate::tui_app::setup_tiers_input::open_tier_dropdown;
use acpc_core::{DelegationPolicy, Harness, TierMode};

use crate::tui_app::input::UiAction;
use crate::tui_app::overlay_state::{HarnessForm, HarnessPane, Overlay, SetupStep, TierRow};
use crate::tui_app::setup_form_input::{submit_form, trigger_form_probe};
use crate::tui_app::setup_input::{
    activate_registry_row, build_fusion_apply, open_model_picker_for_setup_row,
    start_session_from_setup,
};
use crate::tui_app::state::{RenderMetrics, TuiState};
use crate::tui_app::ui_chrome::HitTarget;

pub fn is_setup_target(target: &HitTarget) -> bool {
    matches!(
        target,
        HitTarget::SetupStep(_)
            | HitTarget::SetupStartSession
            | HitTarget::SetupAddCustom
            | HitTarget::SetupSyncRegistry
            | HitTarget::SetupFilterInput
            | HitTarget::SetupConfiguredRow(_)
            | HitTarget::SetupRegistryRow(_)
            | HitTarget::SetupConsentConfirm
            | HitTarget::SetupConsentCancel
            | HitTarget::FormField(_)
            | HitTarget::FormToggleAdvanced
            | HitTarget::FormProbeButton
            | HitTarget::FormSaveButton
            | HitTarget::FormCancelButton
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
    is_double: bool,
    metrics: &RenderMetrics,
    col: u16,
) -> UiAction {
    match target {
        HitTarget::SetupStep(step_idx) => {
            if let Some(Overlay::Setup(setup)) = state.overlay.as_mut() {
                if setup.form.is_some() && setup.step.index() != step_idx {
                    setup.status =
                        "Finish, save, or cancel the harness form before switching tabs."
                            .to_owned();
                    setup.status_is_error = true;
                    return UiAction::None;
                }
                setup.pending_consent = None;
                setup.tier_dropdown = None;
                setup.filtering = false;
                setup.step = SetupStep::from_index(step_idx);
            }
            UiAction::None
        }
        HitTarget::SetupStartSession => {
            if let Some(Overlay::Setup(mut setup)) = state.overlay.take() {
                if setup.configured.is_empty() {
                    state.overlay = Some(Overlay::Setup(setup));
                    return UiAction::None;
                }
                if setup.form.is_some() || setup.pending_consent.is_some() {
                    setup.status =
                        "Finish, save, or cancel the active harness prompt before closing."
                            .to_owned();
                    setup.status_is_error = true;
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
        HitTarget::SetupAddCustom => {
            if let Some(Overlay::Setup(setup)) = state.overlay.as_mut() {
                setup.active_pane = HarnessPane::Configured;
                setup.left_selected = 0;
                setup.filtering = false;
                setup.form = Some(Box::new(HarnessForm::empty()));
            }
            UiAction::None
        }
        HitTarget::SetupSyncRegistry => {
            if let Some(Overlay::Setup(setup)) = state.overlay.as_mut() {
                setup.active_pane = HarnessPane::Configured;
                setup.left_selected = 1;
            }
            UiAction::SyncRegistry
        }
        HitTarget::SetupFilterInput => {
            if let Some(Overlay::Setup(setup)) = state.overlay.as_mut()
                && let Some(rect) = metrics
                    .hit_map
                    .rect_for_target(&HitTarget::SetupFilterInput)
            {
                setup.active_pane = HarnessPane::Registry;
                setup.filtering = true;
                setup.filter.move_cursor_to_visual_col(
                    rect.width.saturating_sub(13) as usize,
                    col.saturating_sub(rect.x + 13) as usize,
                );
            }
            UiAction::None
        }
        HitTarget::SetupConfiguredRow(idx) => {
            if let Some(Overlay::Setup(setup)) = state.overlay.as_mut() {
                let was_selected =
                    setup.active_pane == HarnessPane::Configured && setup.left_selected == idx + 2;
                setup.active_pane = HarnessPane::Configured;
                setup.filtering = false;
                setup.left_selected = idx + 2;
                if (was_selected || is_double)
                    && let Some((id, _)) = setup.configured.get(idx)
                {
                    let id = id.clone();
                    setup.lead_harness = id.clone();
                    return UiAction::SelectDefaultHarness(id);
                }
            }
            UiAction::None
        }
        HitTarget::SetupRegistryRow(idx) => {
            if let Some(Overlay::Setup(setup)) = state.overlay.as_mut() {
                let was_selected =
                    setup.active_pane == HarnessPane::Registry && setup.right_selected == idx;
                setup.active_pane = HarnessPane::Registry;
                setup.filtering = false;
                setup.right_selected = idx;
                if was_selected || is_double {
                    return activate_registry_row(setup, idx);
                }
            }
            UiAction::None
        }
        HitTarget::SetupConsentConfirm => {
            if let Some(Overlay::Setup(setup)) = state.overlay.as_mut()
                && let Some(consent) = setup.pending_consent.take()
            {
                return UiAction::SaveHarness {
                    original_id: None,
                    id: consent.id,
                    harness: Harness {
                        command: consent.command,
                        args: consent.args,
                        env: BTreeMap::new(),
                        login: None,
                        consumer_subscription: false,
                        default_model: None,
                    },
                    discovered_models: Vec::new(),
                    discovered_effort_model: None,
                    discovered_effort_options: Vec::new(),
                    default_effort: None,
                    auto_detect: false,
                };
            }
            UiAction::None
        }
        HitTarget::SetupConsentCancel => {
            if let Some(Overlay::Setup(setup)) = state.overlay.as_mut() {
                setup.pending_consent = None;
            }
            UiAction::None
        }
        HitTarget::FormField(idx) => {
            if let Some(Overlay::Setup(setup)) = state.overlay.as_mut()
                && let Some(form) = setup.form.as_mut()
            {
                let target_slot = match idx {
                    0 => 0,
                    1 => 1,
                    2 => 3,
                    3 => 4,
                    4 => 5,
                    5 => {
                        form.consumer_subscription = !form.consumer_subscription;
                        6
                    }
                    _ => form.focused,
                };
                let max = form.focus_slots().len().saturating_sub(1);
                form.focused = target_slot.min(max);
                if let Some(rect) = metrics.hit_map.rect_for_target(&HitTarget::FormField(idx)) {
                    let width = rect.width.saturating_sub(24).max(12) as usize;
                    let cursor_col = col.saturating_sub(rect.x + 20) as usize;
                    match idx {
                        0 => form
                            .command_line
                            .move_cursor_to_visual_col(width, cursor_col),
                        1 => form
                            .default_model
                            .move_cursor_to_visual_col(width, cursor_col),
                        2 => form
                            .id_override
                            .move_cursor_to_visual_col(width, cursor_col),
                        3 => form.env.move_cursor_to_visual_col(width, cursor_col),
                        4 => form.login.move_cursor_to_visual_col(width, cursor_col),
                        _ => {}
                    }
                }
            } else if let Some(Overlay::Form(form)) = state.overlay.as_mut()
                && idx < form.fields.len()
            {
                form.selected = idx;
                if let Some(rect) = metrics.hit_map.rect_for_target(&HitTarget::FormField(idx)) {
                    let width = rect.width.saturating_sub(24).max(8) as usize;
                    let cursor_col = col.saturating_sub(rect.x + 20) as usize;
                    if let Some(field) = form.fields.get_mut(idx) {
                        match &mut field.kind {
                            crate::tui_app::form_state::FormFieldKind::Text(input)
                            | crate::tui_app::form_state::FormFieldKind::Number {
                                text: input,
                                ..
                            } => input.move_cursor_to_visual_col(width, cursor_col),
                            crate::tui_app::form_state::FormFieldKind::Boolean(value) => {
                                *value = !*value;
                            }
                            crate::tui_app::form_state::FormFieldKind::Enum {
                                options,
                                selected,
                            } if !options.is_empty() => {
                                *selected = (*selected + 1) % options.len();
                            }
                            crate::tui_app::form_state::FormFieldKind::MultiSelect {
                                checked,
                                cursor,
                                ..
                            } => {
                                if let Some(slot) = checked.get_mut(*cursor) {
                                    *slot = !*slot;
                                }
                            }
                            crate::tui_app::form_state::FormFieldKind::Enum { .. } => {}
                        }
                    }
                }
            }
            UiAction::None
        }
        HitTarget::FormToggleAdvanced => {
            if let Some(Overlay::Setup(setup)) = state.overlay.as_mut()
                && let Some(form) = setup.form.as_mut()
            {
                form.show_advanced = !form.show_advanced;
                form.focused = 2;
            }
            UiAction::None
        }
        HitTarget::FormProbeButton => {
            if let Some(Overlay::Setup(setup)) = state.overlay.as_mut()
                && let Some(form) = setup.form.as_mut()
            {
                return trigger_form_probe(form);
            }
            UiAction::None
        }
        HitTarget::FormSaveButton => {
            if let Some(Overlay::Setup(setup)) = state.overlay.as_mut()
                && let Some(form) = setup.form.as_mut()
            {
                return submit_form(form);
            }
            UiAction::None
        }
        HitTarget::FormCancelButton => {
            if let Some(Overlay::Setup(setup)) = state.overlay.as_mut() {
                setup.form = None;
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
                    picker.return_to_setup = Some(setup);
                    let probe = picker.loading.then(|| picker.harness_id.clone());
                    let probe_model = picker.highlighted_model_id();
                    if probe.is_some() {
                        picker.probing_model = probe_model.clone();
                    }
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
