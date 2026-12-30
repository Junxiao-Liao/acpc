use std::time::{Duration, Instant};

use rust_i18n::t;

use crate::strings::app;
use crate::tui_app::form_input_connect::leave_form;
use crate::tui_app::input::UiAction;
use crate::tui_app::input_clipboard::copy_active_selection;
use crate::tui_app::overlay_state::{Overlay, SetupTab};
use crate::tui_app::state::{RenderMetrics, ToastKind, TuiState};
use crate::tui_app::tiers_input::apply_closed_tiers;

pub(super) fn handle_interrupt_key(state: &mut TuiState, metrics: &RenderMetrics) -> UiAction {
    if copy_active_selection(state, metrics)
        || state.cancel_launch()
        || state.cancel_pending_op_if(|op| !op.saves_settings())
    {
        return UiAction::None;
    }
    if let Some(overlay) = &state.overlay.overlay {
        if matches!(
            overlay,
            Overlay::Setup(setup)
                if setup.active_tab == SetupTab::Harnesses
                    && setup.connect.first_run
                    && setup.connect.configured.is_empty()
        ) {
            return UiAction::Quit;
        }
        let action = leave_overlay(state);
        arm_quit_confirmation(state, Instant::now());
        return action;
    }
    if state.session.active_turn.is_some() && !state.session.cancelling_turn {
        state.notifications.last_ctrl_c = None;
        return UiAction::CancelTurn;
    }
    if !state.composer.editor.is_empty() {
        state.composer.editor.clear();
        state.composer.slash_selected = 0;
        state.notifications.last_ctrl_c = None;
        state.set_toast(t!(app::DRAFT_CLEARED).into_owned(), ToastKind::Info);
        return UiAction::None;
    }
    let now = Instant::now();
    if state
        .notifications
        .last_ctrl_c
        .is_some_and(|prev| now.duration_since(prev) <= Duration::from_secs(2))
    {
        return UiAction::Quit;
    }
    arm_quit_confirmation(state, now);
    UiAction::None
}

fn leave_overlay(state: &mut TuiState) -> UiAction {
    state.overlay.hide_open_form();
    match state.overlay.overlay.take().map(underlying_overlay) {
        Some(Overlay::Setup(mut setup)) => {
            if setup.active_tab == SetupTab::Harnesses && setup.connect.form.is_some() {
                leave_form(&mut setup.connect).unwrap_or(UiAction::None)
            } else {
                apply_closed_tiers(state, Box::new(setup.tiers))
            }
        }
        _ => UiAction::None,
    }
}

fn underlying_overlay(overlay: Overlay) -> Overlay {
    match overlay {
        Overlay::ModelPicker(mut picker) => match picker.return_overlay.take() {
            Some(returned) => *returned,
            None => Overlay::ModelPicker(picker),
        },
        other => other,
    }
}

fn arm_quit_confirmation(state: &mut TuiState, now: Instant) {
    state.notifications.last_ctrl_c = Some(now);
    state.set_toast(t!(app::PRESS_CTRL_C_AGAIN).into_owned(), ToastKind::Info);
}
