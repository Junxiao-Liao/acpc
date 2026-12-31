mod bridge_keys;
mod overlay_escape;
mod picker_keys;
mod scroll_keys;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::tui_app::board_view::handle_board_view_key;
use crate::tui_app::connect_input::handle_connect_key;
use crate::tui_app::conversation_tree::handle_tree_key;
use crate::tui_app::form_input::handle_form_key;
use crate::tui_app::input::UiAction;
use crate::tui_app::model_picker_input::handle_model_picker_key;
use crate::tui_app::overlay_state::{ModelPickerState, Overlay, SetupTab};
use crate::tui_app::research_view::handle_research_view_key;
use crate::tui_app::state::{RenderMetrics, TuiState};
use crate::tui_app::tiers_input::{handle_tiers_key, switch_setup_tab};
use crate::tui_app::worker_inspector_keys::handle_worker_inspector_key;
use bridge_keys::handle_bridge_key;
pub(super) use bridge_keys::press_bridge_button;
use overlay_escape::handle_overlay_escape;
use picker_keys::{SessionPicker, handle_mode_picker_key, handle_sessions_key};
use scroll_keys::{page_form, scroll_text_overlay};

pub(crate) fn handle_overlay_key(
    state: &mut TuiState,
    key: KeyEvent,
    metrics: &RenderMetrics,
) -> UiAction {
    if let Some(Overlay::Setup(setup)) = state.overlay.overlay.as_ref() {
        if matches!(key.code, KeyCode::Tab | KeyCode::BackTab)
            && !key
                .modifiers
                .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
            && setup.can_switch_tabs()
            && !state.pending_op_saves_harness()
        {
            let target = setup.active_tab.toggle();
            return switch_setup_tab(state, target);
        }
        return match setup.active_tab {
            SetupTab::Harnesses => handle_connect_key(state, key),
            SetupTab::Tiers => handle_tiers_key(state, key),
        };
    }
    if hide_form(state, key) || page_form(state, key.code, metrics) {
        return UiAction::None;
    }
    if key.code == KeyCode::Esc {
        return handle_overlay_escape(state);
    }
    let Some(mut overlay) = state.overlay.overlay.take() else {
        return UiAction::None;
    };
    let mut keep_overlay = true;
    let action = handle_open_overlay_key(state, &mut overlay, key, metrics, &mut keep_overlay);
    if keep_overlay {
        state.overlay.overlay = Some(overlay);
    }
    action
}

fn hide_form(state: &mut TuiState, key: KeyEvent) -> bool {
    let hides = key.modifiers.contains(KeyModifiers::CONTROL)
        && key.code == KeyCode::Char('f')
        && matches!(state.overlay.overlay, Some(Overlay::Form(_)));
    if hides {
        state.overlay.hide_open_form();
    }
    hides
}

fn handle_open_overlay_key(
    state: &mut TuiState,
    overlay: &mut Overlay,
    key: KeyEvent,
    metrics: &RenderMetrics,
    keep_overlay: &mut bool,
) -> UiAction {
    match overlay {
        Overlay::Help { scroll } => {
            *keep_overlay = key.code != KeyCode::Enter;
            scroll_text_overlay(scroll, key.code, metrics);
            UiAction::None
        }
        Overlay::SideQuestion(view) => {
            scroll_text_overlay(&mut view.scroll, key.code, metrics);
            UiAction::None
        }
        Overlay::ModelPicker(picker) => {
            handle_model_picker_overlay_key(state, picker, key, keep_overlay)
        }
        Overlay::ModePicker {
            modes,
            selected,
            scroll,
        } => handle_mode_picker_key(modes, selected, scroll, key, keep_overlay),
        Overlay::Sessions {
            sessions,
            selected,
            scroll,
            query,
            pending_delete,
        } => {
            let mut picker = SessionPicker {
                sessions,
                selected,
                scroll,
                query,
                pending_delete,
            };
            handle_sessions_key(&mut picker, state.open_session_id(), key)
        }
        Overlay::Tree(view) => handle_tree_key(view, key, keep_overlay),
        Overlay::WorkerInspector {
            scroll, focused, ..
        } => {
            handle_worker_inspector_key(state, scroll, focused, key, metrics);
            UiAction::None
        }
        Overlay::Board(view) => handle_board_view_key(state, view, key, metrics),
        Overlay::Research(view) => {
            handle_research_view_key(state, view, key.code, metrics);
            UiAction::None
        }
        Overlay::Bridge(bridge) => handle_bridge_key(bridge, key, keep_overlay),
        Overlay::Form(form) => handle_form_key(form, key),
        Overlay::Setup(_) => UiAction::None,
    }
}

fn handle_model_picker_overlay_key(
    state: &mut TuiState,
    picker: &mut ModelPickerState,
    key: KeyEvent,
    keep_overlay: &mut bool,
) -> UiAction {
    let action = handle_model_picker_key(picker, key, keep_overlay);
    if !*keep_overlay && let Some(return_overlay) = picker.return_overlay.take() {
        state.overlay.overlay = Some(*return_overlay);
    }
    action
}
