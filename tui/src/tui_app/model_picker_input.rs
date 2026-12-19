use acpc_protocol::capabilities::filter_models;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::tui_app::input::UiAction;
use crate::tui_app::overlay_state::{ModelPickerState, ModelPickerTarget};
use crate::tui_app::setup_input::build_fusion_apply;

fn selected_effort(picker: &ModelPickerState) -> Option<String> {
    picker
        .effort_options
        .get(picker.effort_selected)
        .map(|choice| choice.value.clone())
}

pub fn apply_model_picker_choice(
    picker: &mut ModelPickerState,
    chosen_id: String,
    save_as_harness_default: bool,
    keep_overlay: &mut bool,
) -> UiAction {
    *keep_overlay = false;
    match picker.target {
        ModelPickerTarget::ActiveSession => {
            if save_as_harness_default {
                UiAction::SelectModelAndSaveDefault {
                    harness_id: picker.harness_id.clone(),
                    model_id: chosen_id,
                    effort: selected_effort(picker),
                }
            } else {
                UiAction::SelectTierModel {
                    tier: acpc_protocol::orchestration::Tier::Lead,
                    harness_id: picker.harness_id.clone(),
                    model_id: chosen_id,
                    effort: selected_effort(picker),
                }
            }
        }
        ModelPickerTarget::SessionTier(tier) => UiAction::SelectTierModel {
            tier,
            harness_id: picker.harness_id.clone(),
            model_id: chosen_id,
            effort: selected_effort(picker),
        },
        ModelPickerTarget::HarnessDefault { .. } => UiAction::SetHarnessDefaultModel {
            id: picker.harness_id.clone(),
            model_id: Some(chosen_id),
            effort: selected_effort(picker),
        },
        ModelPickerTarget::SetupTierLead => {
            let effort = selected_effort(picker);
            if let Some(setup) = picker.return_to_setup.as_mut() {
                setup.lead_model = chosen_id;
                if let Some(effort) = effort {
                    setup.lead_effort = effort;
                }
                return UiAction::ApplyFusion(build_fusion_apply(setup, true));
            }
            UiAction::None
        }
        ModelPickerTarget::SetupTierMiddle => {
            let effort = selected_effort(picker);
            if let Some(setup) = picker.return_to_setup.as_mut() {
                setup.middle_model = chosen_id;
                if let Some(effort) = effort {
                    setup.middle_effort = effort;
                }
                return UiAction::ApplyFusion(build_fusion_apply(setup, true));
            }
            UiAction::None
        }
        ModelPickerTarget::SetupTierWorker => {
            let effort = selected_effort(picker);
            if let Some(setup) = picker.return_to_setup.as_mut() {
                setup.worker_model = chosen_id;
                if let Some(effort) = effort {
                    setup.worker_effort = effort;
                }
                return UiAction::ApplyFusion(build_fusion_apply(setup, true));
            }
            UiAction::None
        }
        ModelPickerTarget::FormDefaultModel => {
            let effort = selected_effort(picker);
            if let Some(setup) = picker.return_to_setup.as_mut()
                && let Some(form) = setup.form.as_mut()
            {
                form.default_model.set_value(chosen_id);
                form.default_effort = effort;
            }
            UiAction::None
        }
    }
}

fn move_picker_selection(picker: &mut ModelPickerState, delta: isize, total: usize) {
    picker.selected = if delta < 0 {
        picker.selected.saturating_sub(delta.unsigned_abs())
    } else {
        picker
            .selected
            .saturating_add(delta as usize)
            .min(total.saturating_sub(1))
    };
    if picker.selected < picker.scroll {
        picker.scroll = picker.selected;
    }
    let visible = 8;
    if picker.selected >= picker.scroll + visible {
        picker.scroll = picker.selected + 1 - visible;
    }
}

fn probe_action_for_highlighted(picker: &mut ModelPickerState) -> UiAction {
    if matches!(picker.target, ModelPickerTarget::FormDefaultModel) {
        return UiAction::None;
    }
    let Some(model_id) = picker.highlighted_model_id() else {
        return UiAction::None;
    };
    if picker.model_effort_options.contains_key(&model_id)
        || picker.probing_model.as_deref() == Some(model_id.as_str())
    {
        return UiAction::None;
    }
    picker.loading = true;
    picker.probing_model = Some(model_id.clone());
    UiAction::ProbeActiveHarnessForPicker {
        harness_id: picker.harness_id.clone(),
        model_id: Some(model_id),
    }
}

fn after_model_row_change(picker: &mut ModelPickerState, probe: bool) -> UiAction {
    picker.sync_effort_to_highlighted();
    if probe {
        probe_action_for_highlighted(picker)
    } else {
        UiAction::None
    }
}

pub fn sync_model_picker_row_change(picker: &mut ModelPickerState) -> UiAction {
    after_model_row_change(picker, true)
}

pub fn handle_model_picker_key(
    picker: &mut ModelPickerState,
    key: KeyEvent,
    keep_overlay: &mut bool,
) -> UiAction {
    if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('t') {
        if matches!(picker.target, ModelPickerTarget::FormDefaultModel) {
            return UiAction::None;
        }
        let model_id = picker.highlighted_model_id();
        picker.loading = true;
        picker.probing_model = model_id.clone();
        return UiAction::ProbeActiveHarnessForPicker {
            harness_id: picker.harness_id.clone(),
            model_id,
        };
    }
    if key.modifiers.contains(KeyModifiers::CONTROL)
        && key.code == KeyCode::Char('d')
        && picker.allow_save_default
    {
        if let Some(chosen) = resolve_picker_selection(picker) {
            return apply_model_picker_choice(picker, chosen, true, keep_overlay);
        }
        return UiAction::None;
    }
    let result = filter_models(
        &picker.models,
        picker.current_model.as_deref(),
        picker.query.value(),
    );
    match key.code {
        KeyCode::Up => {
            picker.selected = picker.selected.saturating_sub(1);
            if picker.selected < picker.scroll {
                picker.scroll = picker.selected;
            }
            after_model_row_change(picker, true)
        }
        KeyCode::Down => {
            move_picker_selection(picker, 1, result.matches.len());
            after_model_row_change(picker, true)
        }
        KeyCode::PageUp => {
            move_picker_selection(picker, -8, result.matches.len());
            after_model_row_change(picker, true)
        }
        KeyCode::PageDown => {
            move_picker_selection(picker, 8, result.matches.len());
            after_model_row_change(picker, true)
        }
        KeyCode::Home => {
            picker.selected = 0;
            picker.scroll = 0;
            after_model_row_change(picker, true)
        }
        KeyCode::End => {
            picker.selected = result.matches.len().saturating_sub(1);
            picker.scroll = picker.selected.saturating_sub(7);
            after_model_row_change(picker, true)
        }
        KeyCode::Left | KeyCode::Right
            if !picker.effort_options.is_empty()
                && !key
                    .modifiers
                    .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
        {
            picker.effort_selected = if key.code == KeyCode::Left {
                picker.effort_selected.saturating_sub(1)
            } else {
                (picker.effort_selected + 1).min(picker.effort_options.len() - 1)
            };
            if let (Some(model_id), Some(effort)) =
                (picker.highlighted_model_id(), selected_effort(picker))
            {
                picker.model_efforts.insert(model_id, effort);
            }
            UiAction::None
        }
        KeyCode::Enter => {
            if let Some(chosen) = resolve_picker_selection(picker) {
                return apply_model_picker_choice(picker, chosen, false, keep_overlay);
            }
            UiAction::None
        }
        _ => {
            if picker.query.handle_key(key) {
                picker.selected = 0;
                picker.scroll = 0;
                picker.sync_effort_to_highlighted();
            }
            UiAction::None
        }
    }
}

pub fn resolve_picker_selection(picker: &ModelPickerState) -> Option<String> {
    let result = filter_models(
        &picker.models,
        picker.current_model.as_deref(),
        picker.query.value(),
    );
    if let Some(chosen) = result.matches.get(picker.selected) {
        return Some(chosen.id.clone());
    }
    let custom = picker.query.value().trim();
    (!custom.is_empty()).then(|| custom.to_owned())
}
