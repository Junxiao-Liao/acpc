use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::tui_app::input::UiAction;
use crate::tui_app::overlay_state::{ModelPickerState, ModelPickerTarget, non_empty};

fn selected_effort(picker: &ModelPickerState) -> Option<String> {
    let choice = picker.effort_options.get(picker.effort_selected)?;
    (!choice.value.is_empty()).then(|| choice.value.clone())
}

pub(crate) fn apply_model_picker_choice(
    picker: &mut ModelPickerState,
    chosen_id: String,
    keep_overlay: &mut bool,
) -> UiAction {
    *keep_overlay = false;
    match picker.target {
        ModelPickerTarget::TierModel(slot) => {
            let effort = selected_effort(picker);
            if let Some(return_overlay) = picker.return_overlay.as_mut()
                && let crate::tui_app::overlay_state::Overlay::Setup(setup) =
                    return_overlay.as_mut()
                && let Some(candidate) = setup.tiers.draft.candidate_mut(slot)
            {
                candidate.model_id = non_empty(&chosen_id);
                candidate.effort = effort;
            }
            UiAction::None
        }
        ModelPickerTarget::HarnessDefault { harness_id_index } => {
            let effort = selected_effort(picker);
            if let Some(return_overlay) = picker.return_overlay.as_mut()
                && let crate::tui_app::overlay_state::Overlay::Setup(setup) =
                    return_overlay.as_mut()
                && let Some((id, _)) = setup.tiers.configured.get(harness_id_index).cloned()
            {
                let entry = setup.tiers.draft.defaults.entry(id).or_insert_with(|| {
                    crate::tui_app::tiers_state::HarnessDefaultDraft {
                        model: String::new(),
                        effort: String::new(),
                    }
                });
                entry.model = chosen_id;
                entry.effort = effort.unwrap_or_default();
            }
            UiAction::None
        }
        ModelPickerTarget::FormDefaultModel => {
            let effort = selected_effort(picker);
            if let Some(return_overlay) = picker.return_overlay.as_mut()
                && let crate::tui_app::overlay_state::Overlay::Setup(setup) =
                    return_overlay.as_mut()
                && let Some(form) = setup.connect.form.as_mut()
            {
                form.fields.default_model.set_value(chosen_id);
                form.fields.default_effort = Some(effort.unwrap_or_default());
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
    let is_listed = picker.models.iter().any(|model| model.id == model_id);
    if model_id.is_empty() || !is_listed {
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

pub(crate) fn sync_model_picker_row_change(picker: &mut ModelPickerState) -> UiAction {
    after_model_row_change(picker, true)
}

fn step_effort(picker: &mut ModelPickerState, delta: isize) {
    if picker.effort_options.is_empty() {
        return;
    }
    picker.effort_selected = if delta < 0 {
        picker.effort_selected.saturating_sub(delta.unsigned_abs())
    } else {
        picker
            .effort_selected
            .saturating_add(delta as usize)
            .min(picker.effort_options.len() - 1)
    };
    if let Some(model_id) = picker.highlighted_model_id() {
        if let Some(effort) = selected_effort(picker) {
            picker.model_efforts.insert(model_id, effort);
        } else {
            picker.model_efforts.remove(&model_id);
        }
    }
}

pub(crate) fn handle_model_picker_key(
    picker: &mut ModelPickerState,
    key: KeyEvent,
    keep_overlay: &mut bool,
) -> UiAction {
    let shown = picker.shown_models().len();
    let has_word_modifier = key
        .modifiers
        .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT);
    if picker.effort_focused {
        return match key.code {
            KeyCode::Up => UiAction::None,
            KeyCode::Down => {
                picker.effort_focused = false;
                UiAction::None
            }
            KeyCode::Left if !has_word_modifier => {
                step_effort(picker, -1);
                UiAction::None
            }
            KeyCode::Right if !has_word_modifier => {
                step_effort(picker, 1);
                UiAction::None
            }
            KeyCode::Enter => {
                if let Some(chosen) = picker.highlighted_model_id() {
                    return apply_model_picker_choice(picker, chosen, keep_overlay);
                }
                UiAction::None
            }
            _ => {
                picker.effort_focused = false;
                if picker.query.handle_key(key) {
                    picker.selected = 0;
                    picker.scroll = 0;
                    picker.sync_effort_to_highlighted();
                }
                UiAction::None
            }
        };
    }
    match key.code {
        KeyCode::Up => {
            if picker.selected == 0 && !picker.effort_options.is_empty() {
                picker.effort_focused = true;
                return UiAction::None;
            }
            picker.selected = picker.selected.saturating_sub(1);
            if picker.selected < picker.scroll {
                picker.scroll = picker.selected;
            }
            after_model_row_change(picker, true)
        }
        KeyCode::Down => {
            move_picker_selection(picker, 1, shown);
            after_model_row_change(picker, true)
        }
        KeyCode::PageUp => {
            move_picker_selection(picker, -8, shown);
            after_model_row_change(picker, true)
        }
        KeyCode::PageDown => {
            move_picker_selection(picker, 8, shown);
            after_model_row_change(picker, true)
        }
        KeyCode::Home if picker.query.is_empty() => {
            picker.selected = 0;
            picker.scroll = 0;
            after_model_row_change(picker, true)
        }
        KeyCode::End if picker.query.is_empty() => {
            picker.selected = shown.saturating_sub(1);
            picker.scroll = picker.selected.saturating_sub(7);
            after_model_row_change(picker, true)
        }
        KeyCode::Left | KeyCode::Right
            if !picker.effort_options.is_empty()
                && picker.query.is_empty()
                && !has_word_modifier =>
        {
            step_effort(picker, if key.code == KeyCode::Left { -1 } else { 1 });
            UiAction::None
        }
        KeyCode::Enter => {
            if let Some(chosen) = picker.highlighted_model_id() {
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
