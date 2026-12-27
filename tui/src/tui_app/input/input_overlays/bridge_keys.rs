use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use rust_i18n::t;
use uuid::Uuid;

use crate::remote_host::validate_origin;
use crate::strings::bridge;
use crate::tui_app::bridge_overlay::{
    BridgeButton, BridgeField, BridgeOverlay, BridgeSlot, PendingAnswer, SignInRequest, SignInStep,
};
use crate::tui_app::input::UiAction;

pub(super) fn handle_bridge_key(
    ov: &mut BridgeOverlay,
    key: KeyEvent,
    keep_overlay: &mut bool,
) -> UiAction {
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
                (ov.focused - 1).max(ov.fields().len())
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
        BridgeButton::Forget => Ok(UiAction::ClearBridge),
        BridgeButton::Connect => connect_with_token(ov),
        BridgeButton::SendCode | BridgeButton::SendAgain => send_code(ov, button),
        BridgeButton::SignIn => sign_in(ov),
        BridgeButton::UseToken | BridgeButton::UseEmail => {
            ov.enters_token = button == BridgeButton::UseToken;
            ov.focused = 0;
            if !ov.origin.value().trim().is_empty() {
                ov.focused = 1;
            }
            ov.waits_for = None;
            Ok(UiAction::None)
        }
    };
    let action = pressed.unwrap_or_else(|problem| {
        ov.error = problem;
        UiAction::None
    });
    *keep_overlay = matches!(action, UiAction::None | UiAction::SignInToBridge(_));
    action
}

fn connect_with_token(ov: &BridgeOverlay) -> Result<UiAction, String> {
    if ov.origin.value().trim().is_empty() || !ov.has_token() {
        return Err(t!(bridge::INPUTS_REQUIRED).into_owned());
    }
    Ok(UiAction::EnableBridge {
        origin: typed_origin(ov)?,
        token: ov.typed_token(),
    })
}

fn typed_origin(ov: &BridgeOverlay) -> Result<String, String> {
    validate_origin(ov.origin.value()).map_err(|error| error.to_string())
}

fn send_code(ov: &mut BridgeOverlay, button: BridgeButton) -> Result<UiAction, String> {
    let recipient = ov.recipient();
    if recipient.host.is_empty() || recipient.email.is_empty() {
        return Err(t!(bridge::EMAIL_REQUIRED).into_owned());
    }
    let origin = typed_origin(ov)?;
    Ok(ask_host(
        ov,
        button,
        origin,
        SignInStep::SendCode(recipient),
    ))
}

fn sign_in(ov: &mut BridgeOverlay) -> Result<UiAction, String> {
    let code = ov.code.value().trim().to_owned();
    if code.is_empty() {
        ov.focus(BridgeSlot::Field(BridgeField::Code));
        return Err(t!(bridge::CODE_REQUIRED).into_owned());
    }
    let origin = typed_origin(ov)?;
    let email = ov.recipient().email;
    let step = SignInStep::EnterCode { email, code };
    Ok(ask_host(ov, BridgeButton::SignIn, origin, step))
}

fn ask_host(
    ov: &mut BridgeOverlay,
    button: BridgeButton,
    origin: String,
    step: SignInStep,
) -> UiAction {
    if ov.waits_for.is_some() {
        return UiAction::None;
    }
    let id = Uuid::new_v4();
    ov.error.clear();
    ov.waits_for = Some(PendingAnswer { id, button });
    UiAction::SignInToBridge(SignInRequest { id, origin, step })
}
