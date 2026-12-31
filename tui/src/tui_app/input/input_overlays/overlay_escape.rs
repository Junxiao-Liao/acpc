use crate::tui_app::background::PendingOpKind;
use crate::tui_app::form_input::handle_form_esc;
use crate::tui_app::input::UiAction;
use crate::tui_app::overlay_state::{ModelPickerState, Overlay};
use crate::tui_app::state::TuiState;

pub(super) fn handle_overlay_escape(state: &mut TuiState) -> UiAction {
    if state.cancel_pending_op_if(|op| matches!(op, PendingOpKind::ProbingHarness(_))) {
        return UiAction::None;
    }
    match state.overlay.overlay.take() {
        Some(Overlay::ModelPicker(picker)) => {
            state.overlay.overlay = overlay_after_model_picker_escape(picker);
            UiAction::None
        }
        Some(Overlay::Sessions {
            sessions,
            selected,
            scroll,
            mut query,
            mut pending_delete,
        }) => {
            if pending_delete.take().is_some() {
                state.overlay.overlay = Some(Overlay::Sessions {
                    sessions,
                    selected,
                    scroll,
                    query,
                    pending_delete,
                });
            } else if !query.is_empty() {
                query.clear();
                state.overlay.overlay = Some(Overlay::sessions(sessions, state.open_session_id()));
            }
            UiAction::None
        }
        Some(Overlay::Tree(mut view)) if view.filter_focused => {
            view.filter_focused = false;
            state.overlay.overlay = Some(Overlay::Tree(view));
            UiAction::None
        }
        Some(Overlay::Tree(mut view)) if !view.search.is_empty() => {
            view.clear_search();
            state.overlay.overlay = Some(Overlay::Tree(view));
            UiAction::None
        }
        Some(Overlay::Bridge(mut ov)) if ov.pending_forget => {
            ov.pending_forget = false;
            state.overlay.overlay = Some(Overlay::Bridge(ov));
            UiAction::None
        }
        Some(Overlay::Bridge(mut ov))
            if ov.view != crate::tui_app::bridge_overlay::BridgeView::SavedSignIn
                && ov.has_saved_sign_in =>
        {
            ov.show_saved();
            state.overlay.overlay = Some(Overlay::Bridge(ov));
            UiAction::None
        }
        Some(Overlay::Form(mut form)) => {
            handle_form_esc(&mut form);
            state.overlay.overlay = Some(Overlay::Form(form));
            UiAction::None
        }
        Some(Overlay::WorkerInspector { .. } | Overlay::Board(_))
            if state.streaming.focused_transcript_item.is_none() =>
        {
            state.focus_workers_list();
            UiAction::None
        }
        _ => UiAction::None,
    }
}

fn overlay_after_model_picker_escape(mut picker: Box<ModelPickerState>) -> Option<Overlay> {
    if picker.query.is_empty() {
        return picker.return_overlay.take().map(|overlay| *overlay);
    }
    picker.query.clear();
    picker.selected = 0;
    picker.scroll = 0;
    Some(Overlay::ModelPicker(picker))
}
