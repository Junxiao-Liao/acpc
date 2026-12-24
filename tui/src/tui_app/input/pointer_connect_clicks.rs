use std::collections::BTreeMap;

use acpc_core::Harness;

use crate::tui_app::connect_input::activate_registry_row;
use crate::tui_app::connect_state::ConnectPane;
use crate::tui_app::form_input_connect::{submit_form, trigger_form_probe};
use crate::tui_app::input::UiAction;
use crate::tui_app::overlay_state::{HarnessForm, Overlay};
use crate::tui_app::state::{RenderMetrics, TuiState};
use crate::tui_app::ui_chrome::HitTarget;

pub(crate) fn is_connect_target(target: &HitTarget) -> bool {
    matches!(
        target,
        HitTarget::ConnectAddCustom
            | HitTarget::ConnectSyncRegistry
            | HitTarget::ConnectFilterInput
            | HitTarget::ConnectConfiguredRow(_)
            | HitTarget::ConnectRegistryRow(_)
            | HitTarget::ConnectConsentConfirm
            | HitTarget::ConnectConsentCancel
    )
}

pub(crate) fn dispatch_connect_click(
    state: &mut TuiState,
    target: HitTarget,
    is_double: bool,
    metrics: &RenderMetrics,
    col: u16,
) -> UiAction {
    match target {
        HitTarget::ConnectAddCustom => {
            if let Some(Overlay::Connect(connect)) = state.overlay.overlay.as_mut() {
                connect.active_pane = ConnectPane::Configured;
                connect.left_selected = 0;
                connect.filtering = false;
                connect.form = Some(Box::new(HarnessForm::empty()));
            }
            UiAction::None
        }
        HitTarget::ConnectSyncRegistry => {
            if let Some(Overlay::Connect(connect)) = state.overlay.overlay.as_mut() {
                connect.active_pane = ConnectPane::Configured;
                connect.left_selected = 1;
            }
            UiAction::SyncRegistry
        }
        HitTarget::ConnectFilterInput => {
            if let Some(Overlay::Connect(connect)) = state.overlay.overlay.as_mut()
                && let Some(rect) = metrics
                    .hit_map
                    .rect_for_target(&HitTarget::ConnectFilterInput)
            {
                connect.active_pane = ConnectPane::Registry;
                connect.filtering = true;
                connect.filter.move_cursor_to_visual_col(
                    rect.width.saturating_sub(13) as usize,
                    col.saturating_sub(rect.x + 13) as usize,
                );
            }
            UiAction::None
        }
        HitTarget::ConnectConfiguredRow(idx) => {
            if let Some(Overlay::Connect(connect)) = state.overlay.overlay.as_mut() {
                let was_selected = connect.active_pane == ConnectPane::Configured
                    && connect.left_selected == idx + 2;
                connect.active_pane = ConnectPane::Configured;
                connect.filtering = false;
                connect.left_selected = idx + 2;
                if (was_selected || is_double)
                    && let Some((id, _)) = connect.configured.get(idx)
                {
                    let id = id.clone();
                    return UiAction::SelectDefaultHarness(id);
                }
            }
            UiAction::None
        }
        HitTarget::ConnectRegistryRow(idx) => {
            if let Some(Overlay::Connect(connect)) = state.overlay.overlay.as_mut() {
                let was_selected =
                    connect.active_pane == ConnectPane::Registry && connect.right_selected == idx;
                connect.active_pane = ConnectPane::Registry;
                connect.filtering = false;
                connect.right_selected = idx;
                if was_selected || is_double {
                    return activate_registry_row(connect, idx);
                }
            }
            UiAction::None
        }
        HitTarget::ConnectConsentConfirm => {
            if let Some(Overlay::Connect(connect)) = state.overlay.overlay.as_mut()
                && let Some(consent) = connect.pending_consent.take()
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
        HitTarget::ConnectConsentCancel => {
            if let Some(Overlay::Connect(connect)) = state.overlay.overlay.as_mut() {
                connect.pending_consent = None;
            }
            UiAction::None
        }
        _ => UiAction::None,
    }
}

pub(crate) fn dispatch_connect_form_click(
    state: &mut TuiState,
    target: HitTarget,
    metrics: &RenderMetrics,
    col: u16,
) -> Option<UiAction> {
    let Some(Overlay::Connect(connect)) = state.overlay.overlay.as_mut() else {
        return None;
    };
    match target {
        HitTarget::FormField(idx) => {
            if let Some(form) = connect.form.as_mut() {
                let target_slot = match idx {
                    0 => 0,
                    1 => 1,
                    4 => 2,
                    2 => 4,
                    3 => 5,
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
            }
            Some(UiAction::None)
        }
        HitTarget::FormToggleAdvanced => {
            if let Some(form) = connect.form.as_mut() {
                form.show_advanced = !form.show_advanced;
                form.focused = 3;
            }
            Some(UiAction::None)
        }
        HitTarget::FormProbeButton => {
            if let Some(form) = connect.form.as_mut() {
                return Some(trigger_form_probe(form));
            }
            Some(UiAction::None)
        }
        HitTarget::FormSaveButton => {
            if let Some(form) = connect.form.as_mut() {
                return Some(submit_form(form));
            }
            Some(UiAction::None)
        }
        HitTarget::FormCancelButton => {
            connect.form = None;
            Some(UiAction::None)
        }
        _ => None,
    }
}
