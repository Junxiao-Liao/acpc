use acpc_protocol::approvals::DecisionAcknowledgment;
use acpc_protocol::elicitation::FormDecision;
use uuid::Uuid;

use crate::tui_app::overlay_state::Overlay;
use crate::tui_app::session_ops::ActiveSession;
use crate::tui_app::state::{ToastKind, TuiState};

const INVALID_MESSAGE: &str =
    "That answer does not match the requested form; the form is still open.";

pub async fn resolve_form(
    active: Option<&ActiveSession>,
    state: &mut TuiState,
    id: Uuid,
    decision: FormDecision,
) {
    let mut invalid = false;
    if let Some(live) = active {
        match live.live.broker().resolve_form(id, decision).await {
            Ok(DecisionAcknowledgment::Invalid) => {
                invalid = true;
                let message = INVALID_MESSAGE.to_owned();
                if let Some(Overlay::Form(form)) = &mut state.overlay
                    && form.decision_id == id
                {
                    form.error = message.clone();
                }
                state.notice = message;
            }
            Ok(_) => {
                if state.notice == INVALID_MESSAGE {
                    state.notice.clear();
                }
                if let Some(Overlay::Form(form)) = &state.overlay
                    && form.decision_id == id
                {
                    state.overlay = None;
                }
            }
            Err(error) => {
                state.set_toast(format!("Form resolution failed: {error}"), ToastKind::Error);
            }
        }
    }
    if !invalid
        && state.pending_forms.len() <= 1
        && state.notice == "Form input required (press Ctrl+F)."
    {
        state.notice.clear();
    }
}
