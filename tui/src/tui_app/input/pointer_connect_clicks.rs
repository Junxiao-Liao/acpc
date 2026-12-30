use crate::tui_app::connect_form_render::{FORM_VALUE_OFFSET, form_input_width};
use crate::tui_app::connect_input::activate_registry_row;
use crate::tui_app::connect_state::ConnectPane;
use crate::tui_app::form_input_connect::{load_models_of_form, submit_form};
use crate::tui_app::input::UiAction;
use crate::tui_app::overlay_state::{HarnessForm, HarnessFormRow, Overlay};
use crate::tui_app::state::{RenderMetrics, TuiState};
use crate::tui_app::ui_chrome::{HitTarget, SEARCH_LABEL_WIDTH};

pub(crate) fn is_connect_target(target: &HitTarget) -> bool {
    matches!(
        target,
        HitTarget::ConnectAddCustom
            | HitTarget::ConnectSyncRegistry
            | HitTarget::ConnectFilterInput
            | HitTarget::ConnectConfiguredRow(_)
            | HitTarget::ConnectRegistryRow(_)
    )
}

pub(crate) fn dispatch_connect_click(
    state: &mut TuiState,
    target: &HitTarget,
    is_double: bool,
    metrics: &RenderMetrics,
    col: u16,
) -> UiAction {
    if state.overlay.overlay.as_ref().is_some_and(|overlay| {
        matches!(
            overlay,
            Overlay::Setup(setup) if setup.connect.pending_delete.is_some()
        )
    }) {
        return UiAction::None;
    }
    match target {
        HitTarget::ConnectAddCustom => {
            if let Some(Overlay::Setup(setup)) = state.overlay.overlay.as_mut() {
                setup.connect.active_pane = ConnectPane::Configured;
                setup.connect.left_selected = 0;
                setup.connect.filtering = false;
                setup.connect.form = Some(Box::new(HarnessForm::empty()));
            }
            UiAction::None
        }
        HitTarget::ConnectSyncRegistry => {
            if let Some(Overlay::Setup(setup)) = state.overlay.overlay.as_mut() {
                setup.connect.active_pane = ConnectPane::Configured;
                setup.connect.left_selected = 1;
            }
            UiAction::SyncRegistry
        }
        HitTarget::ConnectFilterInput => {
            if let Some(Overlay::Setup(setup)) = state.overlay.overlay.as_mut()
                && let Some(rect) = metrics.hit_map.area_of(&HitTarget::ConnectFilterInput)
            {
                setup.connect.active_pane = ConnectPane::Registry;
                setup.connect.filtering = true;
                setup.connect.filter.move_cursor_to_visual_col(
                    rect.width.saturating_sub(SEARCH_LABEL_WIDTH) as usize,
                    col.saturating_sub(rect.x + SEARCH_LABEL_WIDTH) as usize,
                );
            }
            UiAction::None
        }
        &HitTarget::ConnectConfiguredRow(idx) => {
            if let Some(Overlay::Setup(setup)) = state.overlay.overlay.as_mut() {
                let was_selected = setup.connect.active_pane == ConnectPane::Configured
                    && setup.connect.left_selected == idx + 2;
                setup.connect.active_pane = ConnectPane::Configured;
                setup.connect.filtering = false;
                setup.connect.left_selected = idx + 2;
                if (was_selected || is_double)
                    && let Some((id, _)) = setup.connect.configured.get(idx)
                {
                    let id = id.clone();
                    return UiAction::SelectDefaultHarness(id);
                }
            }
            UiAction::None
        }
        &HitTarget::ConnectRegistryRow(idx) => {
            if let Some(Overlay::Setup(setup)) = state.overlay.overlay.as_mut() {
                let was_selected = setup.connect.active_pane == ConnectPane::Registry
                    && setup.connect.right_selected == idx;
                setup.connect.active_pane = ConnectPane::Registry;
                setup.connect.filtering = false;
                setup.connect.right_selected = idx;
                if was_selected || is_double {
                    return activate_registry_row(&mut setup.connect, idx);
                }
            }
            UiAction::None
        }
        _ => UiAction::None,
    }
}

pub(crate) fn dispatch_connect_form_click(
    state: &mut TuiState,
    target: &HitTarget,
    metrics: &RenderMetrics,
    col: u16,
) -> Option<UiAction> {
    let Some(Overlay::Setup(setup)) = state.overlay.overlay.as_mut() else {
        return None;
    };
    let &HitTarget::FormField(index) = target else {
        return None;
    };
    let form = setup.connect.form.as_mut()?;
    let row = form.rows().get(index).copied()?;
    form.focused = row;
    match row {
        HarnessFormRow::LoadModels => return Some(load_models_of_form(form)),
        HarnessFormRow::Account => {
            form.fields.consumer_subscription = !form.fields.consumer_subscription;
        }
        HarnessFormRow::Submit => return Some(submit_form(&mut setup.connect)),
        _ => {}
    }
    if let Some(input) = form.text_input_mut(row)
        && let Some(place) = metrics.hit_map.area_of(target)
    {
        input.move_cursor_to_visual_col(
            form_input_width(place.width),
            usize::from(col.saturating_sub(place.x + FORM_VALUE_OFFSET)),
        );
    }
    Some(UiAction::None)
}
