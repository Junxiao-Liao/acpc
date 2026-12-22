use acpc_protocol::capabilities::filter_models;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::tui_app::input::UiAction;
use crate::tui_app::overlay_state::{ModelPickerState, ModelPickerTarget};

fn selected_effort(picker: &ModelPickerState) -> Option<String> {
    picker
        .effort_options
        .get(picker.effort_selected)
        .map(|choice| choice.value.clone())
}

pub fn apply_model_picker_choice(
    picker: &mut ModelPickerState,
    chosen_id: String,
    keep_overlay: &mut bool,
) -> UiAction {
    *keep_overlay = false;
    match picker.target {
        ModelPickerTarget::TierModel(tier) => {
            let effort = selected_effort(picker);
            if let Some(return_overlay) = picker.return_overlay.as_mut()
                && let crate::tui_app::overlay_state::Overlay::Tiers(screen) =
                    return_overlay.as_mut()
            {
                if chosen_id.is_empty() {
                    screen.draft.set_model(tier, String::new());
                    screen.draft.set_effort(tier, String::new());
                } else {
                    let changed = screen.draft.model(tier) != chosen_id;
                    screen.draft.set_model(tier, chosen_id);
                    if changed {
                        screen.draft.set_effort(tier, String::new());
                    }
                    if let Some(effort) = effort {
                        screen.draft.set_effort(tier, effort);
                    }
                }
            }
            UiAction::None
        }
        ModelPickerTarget::HarnessDefault { harness_id_index } => {
            let effort = selected_effort(picker);
            if let Some(return_overlay) = picker.return_overlay.as_mut()
                && let crate::tui_app::overlay_state::Overlay::Tiers(screen) =
                    return_overlay.as_mut()
                && let Some((id, _)) = screen.configured.get(harness_id_index).cloned()
            {
                let entry = screen.draft.defaults.entry(id).or_insert_with(|| {
                    crate::tui_app::tiers_state::HarnessDefaultDraft {
                        model: String::new(),
                        effort: String::new(),
                    }
                });
                if chosen_id.is_empty() {
                    entry.model = String::new();
                    entry.effort = String::new();
                } else {
                    let changed = entry.model != chosen_id;
                    entry.model = chosen_id;
                    if changed {
                        entry.effort = String::new();
                    }
                    if let Some(effort) = effort {
                        entry.effort = effort;
                    }
                }
            }
            UiAction::None
        }
        ModelPickerTarget::FormDefaultModel => {
            let effort = selected_effort(picker);
            if let Some(return_overlay) = picker.return_overlay.as_mut()
                && let crate::tui_app::overlay_state::Overlay::Connect(connect) =
                    return_overlay.as_mut()
                && let Some(form) = connect.form.as_mut()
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
    if model_id.is_empty() {
        return UiAction::None;
    }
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
                return apply_model_picker_choice(picker, chosen, keep_overlay);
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
