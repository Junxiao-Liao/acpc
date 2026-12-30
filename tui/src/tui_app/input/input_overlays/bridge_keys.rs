use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use rust_i18n::t;
use uuid::Uuid;

use crate::bridge::web_address::server_origin;
use crate::strings::bridge;
use crate::tui_app::bridge_overlay::{
    BridgeButton, BridgeField, BridgeOverlay, BridgeSlot, BridgeView, NewSignIn, SignInRequest,
};
use crate::tui_app::input::{UiAction, delete_confirmation_answer};

pub(super) fn handle_bridge_key(
    ov: &mut BridgeOverlay,
    key: KeyEvent,
    keep_overlay: &mut bool,
) -> UiAction {
    if ov.pending_forget {
        if let Some(confirmed) = delete_confirmation_answer(key.code) {
            ov.pending_forget = false;
            if confirmed {
                *keep_overlay = false;
                return UiAction::ClearBridge;
            }
        }
        return UiAction::None;
    }
    let slots = ov.slots().len();
    match (key.code, ov.focused_slot()) {
        (KeyCode::Down, _) => {
            ov.focused = (ov.focused + 1) % slots;
            UiAction::None
        }
        (KeyCode::Up, _) => {
            ov.focused = (ov.focused + slots - 1) % slots;
            UiAction::None
        }
        (KeyCode::Left | KeyCode::Right, Some(BridgeSlot::Button(_)))
            if !key
                .modifiers
                .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
        {
            ov.focused = if key.code == KeyCode::Left {
                ov.focused.saturating_sub(1).max(ov.fields().len())
            } else {
                (ov.focused + 1).min(slots - 1)
            };
            UiAction::None
        }
        (KeyCode::Enter, Some(BridgeSlot::Button(button))) => {
            press_bridge_button(ov, button, keep_overlay)
        }
        (KeyCode::Enter, _) => {
            ov.focused += 1;
            UiAction::None
        }
        _ => {
            if let Some(input) = ov.focused_input_mut() {
                input.handle_key(key);
            }
            UiAction::None
        }
    }
}

pub(in crate::tui_app::input) fn press_bridge_button(
    ov: &mut BridgeOverlay,
    button: BridgeButton,
    keep_overlay: &mut bool,
) -> UiAction {
    let pressed = match button {
        BridgeButton::Disconnect => Ok(UiAction::DisableBridge),
        BridgeButton::Forget => {
            ov.pending_forget = true;
            ov.error.clear();
            Ok(UiAction::None)
        }
        BridgeButton::CopyLink => Ok(UiAction::CopyBridgeLink),
        BridgeButton::Connect => connect(ov),
        BridgeButton::SignIn => sign_in(ov),
        BridgeButton::UseToken => Ok(change_form(ov, BridgeView::TokenForm)),
        BridgeButton::UsePassword | BridgeButton::ChangeSignIn => {
            Ok(change_form(ov, BridgeView::PasswordForm))
        }
        BridgeButton::Back => {
            ov.show_saved();
            Ok(UiAction::None)
        }
    };
    let action = pressed.unwrap_or_else(|problem| {
        ov.error = problem;
        UiAction::None
    });
    *keep_overlay = !matches!(action, UiAction::DisableBridge);
    action
}

fn change_form(ov: &mut BridgeOverlay, view: BridgeView) -> UiAction {
    ov.show_form(view);
    UiAction::None
}

fn connect(ov: &mut BridgeOverlay) -> Result<UiAction, String> {
    let sign_in = if ov.view == BridgeView::TokenForm {
        require_filled(ov, t!(bridge::TOKEN_REQUIRED).as_ref())?;
        Some(NewSignIn {
            token: ov.token.value().trim().to_owned(),
            name: None,
        })
    } else {
        None
    };
    Ok(UiAction::EnableBridge {
        origin: typed_origin(ov)?,
        sign_in,
    })
}

fn require_filled(ov: &mut BridgeOverlay, problem: &str) -> Result<(), String> {
    let empty = ov
        .fields()
        .iter()
        .find(|field| ov.input(**field).value().trim().is_empty());
    match empty {
        Some(field) => {
            ov.focus(BridgeSlot::Field(*field));
            Err(problem.to_owned())
        }
        None => Ok(()),
    }
}

fn typed_origin(ov: &mut BridgeOverlay) -> Result<String, String> {
    match server_origin(ov.web_address.value()) {
        Ok(origin) => {
            ov.web_address.set_value(origin.clone());
            Ok(origin)
        }
        Err(error) => {
            ov.focus(BridgeSlot::Field(BridgeField::WebAddress));
            Err(error.to_string())
        }
    }
}

fn sign_in(ov: &mut BridgeOverlay) -> Result<UiAction, String> {
    require_filled(ov, t!(bridge::ACCOUNT_REQUIRED).as_ref())?;
    let origin = typed_origin(ov)?;
    if ov.waits_for.is_some() {
        return Ok(UiAction::None);
    }
    let id = Uuid::new_v4();
    ov.error.clear();
    ov.waits_for = Some(id);
    Ok(UiAction::SignInToBridge(SignInRequest {
        id,
        origin,
        name: ov.name.value().trim().to_owned(),
        password: ov.password.value().to_owned(),
    }))
}
