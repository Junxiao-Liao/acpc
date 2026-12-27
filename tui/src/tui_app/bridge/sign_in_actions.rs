use rust_i18n::t;
use tokio::sync::mpsc;
use uuid::Uuid;

use crate::bridge::email_sign_in::{SignedIn, exchange_code, remote_client, request_code};
use crate::strings::bridge;
use crate::tui_app::bridge_actions::{EnableBridgeContext, enable_bridge};
use crate::tui_app::bridge_overlay::{
    BridgeField, BridgeOverlay, BridgeSlot, CodeRecipient, SignInRequest, SignInStep,
};
use crate::tui_app::overlay_state::Overlay;
use crate::tui_app::session_ops::SessionBgResult;
use crate::tui_app::state::TuiState;

pub(crate) fn spawn_sign_in_request(
    SignInRequest { id, origin, step }: SignInRequest,
    results: mpsc::UnboundedSender<SessionBgResult>,
) {
    tokio::spawn(async move {
        let result = match step {
            SignInStep::SendCode(recipient) => SessionBgResult::BridgeCodeSent {
                id,
                outcome: send_code(&origin, recipient)
                    .await
                    .map_err(|error| error.to_string()),
            },
            SignInStep::EnterCode { email, code } => SessionBgResult::BridgeSignedIn {
                id,
                outcome: enter_code(&origin, &email, &code)
                    .await
                    .map_err(|error| error.to_string()),
                origin,
            },
        };
        let _ = results.send(result);
    });
}

async fn send_code(origin: &str, recipient: CodeRecipient) -> anyhow::Result<CodeRecipient> {
    request_code(&remote_client()?, origin, &recipient.email).await?;
    Ok(recipient)
}

async fn enter_code(origin: &str, email: &str, code: &str) -> anyhow::Result<SignedIn> {
    exchange_code(&remote_client()?, origin, email, code).await
}

fn waiting_overlay(state: &mut TuiState, id: Uuid) -> Option<&mut BridgeOverlay> {
    match state.overlay.overlay.as_mut() {
        Some(Overlay::Bridge(ov)) => ov.takes_answer(id).then_some(&mut **ov),
        _ => None,
    }
}

pub(crate) fn show_code_request(
    state: &mut TuiState,
    id: Uuid,
    outcome: Result<CodeRecipient, String>,
) {
    let Some(ov) = waiting_overlay(state, id) else {
        return;
    };
    match outcome {
        Ok(recipient) => {
            ov.code_sent_to = Some(recipient);
            ov.code.set_value(String::new());
            ov.focus(BridgeSlot::Field(BridgeField::Code));
        }
        Err(error) => ov.error = error,
    }
}

pub(crate) async fn finish_sign_in(
    id: Uuid,
    origin: String,
    outcome: Result<SignedIn, String>,
    ctx: EnableBridgeContext<'_>,
) {
    let Some(ov) = waiting_overlay(ctx.state, id) else {
        return;
    };
    match outcome {
        Ok(signed_in) => {
            ctx.state.overlay.overlay = None;
            Box::pin(enable_bridge(origin, Some(signed_in.token), ctx)).await;
        }
        Err(error) => ov.error = t!(bridge::SIGN_IN_FAILED, error = error).into_owned(),
    }
}
