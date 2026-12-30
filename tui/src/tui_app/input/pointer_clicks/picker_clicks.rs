use crate::tui_app::conversation_tree::click_tree_row;
use crate::tui_app::input::UiAction;
use crate::tui_app::model_picker_input::{apply_model_picker_choice, sync_model_picker_row_change};
use crate::tui_app::overlay_state::{ModelPickerState, Overlay, matching_sessions, session_at_row};
use crate::tui_app::state::{RenderMetrics, TuiState};
use crate::tui_app::ui_chrome::{HitTarget, SEARCH_LABEL_WIDTH, search_input_width};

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
            pending_delete,
        }) => {
            if pending_delete.is_some() {
                state.overlay.overlay = Some(Overlay::Sessions {
                    sessions,
                    selected,
                    scroll,
                    query,
                    pending_delete,
                });
                return UiAction::None;
            }
            let action = match session_at_row(&sessions, query.value(), idx) {
                _ if selected != idx && !is_double => UiAction::None,
                _ if idx == 0 => UiAction::NewSession,
                Some(id) => UiAction::ResumeSession(id),
                None => UiAction::None,
            };
            let selected = idx.min(matching_sessions(&sessions, query.value()).count());
            state.overlay.overlay = Some(Overlay::Sessions {
                sessions,
                selected,
                scroll,
                query,
                pending_delete,
            });
            action
        }
        Some(Overlay::Tree(mut view)) => {
            let mut keep_overlay = true;
            let action = click_tree_row(&mut view, idx, is_double, &mut keep_overlay);
            state.overlay.overlay = keep_overlay.then_some(Overlay::Tree(view));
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
    picker.effort_focused = false;
    let was_selected = picker.selected == idx;
    picker.selected = idx;
    if (was_selected || is_double)
        && let Some(chosen) = picker.highlighted_model_id()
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

pub(super) fn click_picker_effort(state: &mut TuiState) {
    if let Some(Overlay::ModelPicker(picker)) = state.overlay.overlay.as_mut() {
        select_next_effort(picker);
    }
}

fn select_next_effort(picker: &mut ModelPickerState) {
    if picker.effort_options.is_empty() {
        return;
    }
    picker.effort_selected = (picker.effort_selected + 1) % picker.effort_options.len();
    picker.effort_focused = !picker.query.is_empty();
    let effort = picker
        .effort_options
        .get(picker.effort_selected)
        .map(|choice| choice.value.clone());
    if let (Some(model_id), Some(effort)) = (picker.highlighted_model_id(), effort) {
        picker.model_efforts.insert(model_id, effort);
    }
}

pub(super) fn click_picker_search_input(state: &mut TuiState, metrics: &RenderMetrics, col: u16) {
    let Some(rect) = metrics.hit_map.area_of(&HitTarget::PickerSearchInput) else {
        return;
    };
    let query = match state.overlay.overlay.as_mut() {
        Some(Overlay::ModelPicker(picker)) => {
            picker.effort_focused = false;
            &mut picker.query
        }
        Some(Overlay::Sessions { query, .. }) => query,
        Some(Overlay::Tree(view)) => {
            view.filter_focused = false;
            &mut view.search
        }
        _ => return,
    };
    query.move_cursor_to_visual_col(
        search_input_width(rect.width),
        usize::from(col.saturating_sub(rect.x + SEARCH_LABEL_WIDTH)),
    );
}
