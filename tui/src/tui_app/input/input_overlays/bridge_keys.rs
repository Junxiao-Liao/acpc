use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use rust_i18n::t;

use crate::remote_host::validate_origin;
use crate::strings::bridge;
use crate::tui_app::input::UiAction;
use crate::tui_app::overlay_state::BridgeOverlay;

pub(super) fn handle_bridge_key(
    ov: &mut BridgeOverlay,
    key: KeyEvent,
    keep_overlay: &mut bool,
) -> UiAction {
    let slots = ov.slot_count();
    match key.code {
        KeyCode::Down => {
            ov.focused = (ov.focused + 1) % slots;
            UiAction::None
        }
        KeyCode::Up => {
            ov.focused = (ov.focused + slots - 1) % slots;
            UiAction::None
        }
        KeyCode::Left | KeyCode::Right
            if ov.focused >= 2
                && !key
                    .modifiers
                    .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
        {
            ov.focused = if key.code == KeyCode::Left || slots == 3 {
                2
            } else {
                3
            };
            UiAction::None
        }
        KeyCode::Enter => activate_bridge_slot(ov, keep_overlay),
        _ => {
            match ov.focused {
                0 => {
                    ov.origin.handle_key(key);
                }
                1 => {
                    ov.token.handle_key(key);
                }
                _ => {}
            }
            UiAction::None
        }
    }
}

fn activate_bridge_slot(ov: &mut BridgeOverlay, keep_overlay: &mut bool) -> UiAction {
    if ov.focused < 2 {
        ov.focused += 1;
        return UiAction::None;
    }
    if ov.focused == 3 {
        *keep_overlay = false;
        return if ov.enabled {
            UiAction::DisableBridge
        } else {
            UiAction::ClearBridge
        };
    }
    let action = submit_bridge(ov);
    *keep_overlay = matches!(action, UiAction::None);
    action
}

pub(in crate::tui_app::input) fn submit_bridge(ov: &mut BridgeOverlay) -> UiAction {
    if !ov.inputs_valid() {
        ov.error = t!(bridge::INPUTS_REQUIRED).into_owned();
        return UiAction::None;
    }
    match validate_origin(ov.origin.value()) {
        Ok(origin) => UiAction::EnableBridge {
            origin,
            token: ov.resolved_token(),
        },
        Err(error) => {
            ov.error = error.to_string();
            UiAction::None
        }
    }
}
