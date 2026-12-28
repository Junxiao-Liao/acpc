use rust_i18n::t;
use tokio::sync::mpsc;
use uuid::Uuid;

use crate::bridge::account_sign_in::{self, SignedIn, remote_client};
use crate::strings::bridge;
use crate::tui_app::bridge_actions::{EnableBridgeContext, enable_bridge};
use crate::tui_app::bridge_overlay::{BridgeOverlay, NewSignIn, SignInRequest};
use crate::tui_app::overlay_state::Overlay;
use crate::tui_app::session_ops::SessionBgResult;
use crate::tui_app::state::TuiState;

pub(crate) fn spawn_sign_in_request(
    request: SignInRequest,
    results: mpsc::UnboundedSender<SessionBgResult>,
) {
    tokio::spawn(async move {
        let outcome = sign_in(&request).await.map_err(|error| error.to_string());
        let _ = results.send(SessionBgResult::BridgeSignedIn {
            id: request.id,
            origin: request.origin,
            outcome,
        });
    });
}

async fn sign_in(request: &SignInRequest) -> anyhow::Result<SignedIn> {
    let SignInRequest {
        origin,
        name,
        password,
        ..
    } = request;
    account_sign_in::sign_in(&remote_client()?, origin, name, password).await
}

fn waiting_overlay(state: &mut TuiState, id: Uuid) -> Option<&mut BridgeOverlay> {
    match state.overlay.overlay.as_mut() {
        Some(Overlay::Bridge(ov)) => ov.takes_answer(id).then_some(&mut **ov),
        _ => None,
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
            let new_sign_in = NewSignIn {
                token: signed_in.token,
                name: Some(signed_in.name),
            };
            Box::pin(enable_bridge(origin, Some(new_sign_in), ctx)).await;
        }
        Err(error) => ov.error = t!(bridge::SIGN_IN_FAILED, error = error).into_owned(),
    }
}
