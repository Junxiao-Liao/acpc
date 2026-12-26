use crate::tui_app::input::UiAction;
use crate::tui_app::model_picker_input::{
    apply_model_picker_choice, resolve_picker_selection, sync_model_picker_row_change,
};
use crate::tui_app::overlay_state::{
    ModelPickerState, ModelPickerTarget, Overlay, matching_sessions, session_at_row,
};
use crate::tui_app::state::{RenderMetrics, TuiState};
use crate::tui_app::tree_overlay::choose_turn;
use crate::tui_app::ui_chrome::HitTarget;

pub(super) fn click_picker_row(state: &mut TuiState, idx: usize, is_double: bool) -> UiAction {
    match state.overlay.overlay.take() {
        Some(Overlay::ModelPicker(picker)) => click_model_row(state, picker, idx, is_double),
        Some(Overlay::ModePicker {
            modes,
            selected,
            scroll,
        }) => {
            if (selected == idx || is_double)
                && let Some(choice) = modes.get(idx)
            {
                return UiAction::SetMode(choice.value.clone());
            }
            let selected = idx.min(modes.len().saturating_sub(1));
            state.overlay.overlay = Some(Overlay::ModePicker {
                modes,
                selected,
                scroll,
            });
            UiAction::None
        }
        Some(Overlay::Sessions {
            sessions,
            selected,
            scroll,
            query,
        }) => {
            if selected == idx || is_double {
                if idx == 0 {
                    return UiAction::NewSession;
                }
                if let Some(id) = session_at_row(&sessions, query.value(), idx) {
                    return UiAction::ResumeSession(id);
                }
            }
            let selected = idx.min(matching_sessions(&sessions, query.value()).count());
            state.overlay.overlay = Some(Overlay::Sessions {
                sessions,
                selected,
                scroll,
                query,
            });
            UiAction::None
        }
        Some(Overlay::Tree(mut tree)) => {
            let mut keep_overlay = true;
            let action = if (tree.selected == idx || is_double) && !tree.confirming {
                choose_turn(&mut tree, &mut keep_overlay)
            } else {
                UiAction::None
            };
            tree.selected = idx.min(tree.turns.len().saturating_sub(1));
            state.overlay.overlay = Some(Overlay::Tree(tree));
            action
        }
        other => {
            state.overlay.overlay = other;
            UiAction::None
        }
    }
}

fn click_model_row(
    state: &mut TuiState,
    mut picker: Box<ModelPickerState>,
    idx: usize,
    is_double: bool,
) -> UiAction {
    let was_selected = picker.selected == idx;
    picker.selected = idx;
    if (was_selected || is_double)
        && let Some(chosen) = resolve_picker_selection(&picker)
    {
        let mut keep = true;
        let action = apply_model_picker_choice(&mut picker, chosen, &mut keep);
        if !keep && let Some(return_overlay) = picker.return_overlay.take() {
            state.overlay.overlay = Some(*return_overlay);
        }
        return action;
    }
    let action = sync_model_picker_row_change(&mut picker);
    state.overlay.overlay = Some(Overlay::ModelPicker(picker));
    action
}

pub(super) fn click_picker_action(state: &mut TuiState, kind: &str) -> UiAction {
    let Some(Overlay::ModelPicker(mut picker)) = state.overlay.overlay.take() else {
        return UiAction::None;
    };
    let action = match kind {
        "probe" => probe_highlighted_model(&mut picker),
        "effort" => {
            select_next_effort(&mut picker);
            UiAction::None
        }
        _ => UiAction::None,
    };
    state.overlay.overlay = Some(Overlay::ModelPicker(picker));
    action
}

fn probe_highlighted_model(picker: &mut ModelPickerState) -> UiAction {
    if matches!(picker.target, ModelPickerTarget::FormDefaultModel) {
        return UiAction::None;
    }
    let model_id = picker.highlighted_model_id();
    picker.loading = true;
    picker.probing_model = model_id.clone();
    UiAction::ProbeActiveHarnessForPicker {
        harness_id: picker.harness_id.clone(),
        model_id,
    }
}

fn select_next_effort(picker: &mut ModelPickerState) {
    if picker.effort_options.is_empty() {
        return;
    }
    picker.effort_selected = (picker.effort_selected + 1) % picker.effort_options.len();
    let effort = picker
        .effort_options
        .get(picker.effort_selected)
        .map(|choice| choice.value.clone());
    if let (Some(model_id), Some(effort)) = (picker.highlighted_model_id(), effort) {
        picker.model_efforts.insert(model_id, effort);
    }
}

pub(super) fn click_picker_search_input(state: &mut TuiState, metrics: &RenderMetrics, col: u16) {
    let Some(rect) = metrics
        .hit_map
        .rect_for_target(&HitTarget::PickerSearchInput)
    else {
        return;
    };
    match state.overlay.overlay.as_mut() {
        Some(Overlay::ModelPicker(picker)) => picker.query.move_cursor_to_visual_col(
            rect.width.saturating_sub(18) as usize,
            col.saturating_sub(rect.x + 9) as usize,
        ),
        Some(Overlay::Sessions { query, .. }) => query.move_cursor_to_visual_col(
            rect.width.saturating_sub(14) as usize,
            col.saturating_sub(rect.x + 10) as usize,
        ),
        _ => {}
    }
}
