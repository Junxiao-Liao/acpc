use acpc_core::approvals::answer_too_long;
use acpc_protocol::approvals::DecisionAcknowledgment;
use acpc_protocol::elicitation::FormDecision;
use uuid::Uuid;

use rust_i18n::t;

use crate::strings::forms;
use crate::tui_app::form_state::FormState;
use crate::tui_app::overlay_state::Overlay;
use crate::tui_app::session_ops::ActiveSession;
use crate::tui_app::state::{ToastKind, TuiState};

pub(crate) async fn resolve_form(
    active: Option<&ActiveSession>,
    state: &mut TuiState,
    id: Uuid,
    decision: FormDecision,
) {
    let Some(active) = active else {
        keep_form_open(state, id, t!(forms::ASKER_GONE).into_owned());
        return;
    };
    let too_long = match &decision {
        FormDecision::Accept { content, .. } => answer_too_long(content),
        FormDecision::Decline | FormDecision::Cancel => None,
    };
    match active.live.broker().resolve_form(id, decision).await {
        Ok(DecisionAcknowledgment::Resolved | DecisionAcknowledgment::AlreadyResolved) => {
            state.overlay.close_form(id);
        }
        Ok(DecisionAcknowledgment::Invalid) => {
            let problem = too_long.unwrap_or_else(|| t!(forms::INVALID_ANSWER).into_owned());
            keep_form_open(state, id, problem);
        }
        Ok(DecisionAcknowledgment::Unknown) => {
            keep_form_open(state, id, t!(forms::NO_LONGER_OPEN).into_owned());
        }
        Err(error) => {
            let message = t!(forms::NOT_SENT, error = error).into_owned();
            keep_form_open(state, id, message);
        }
    }
}

fn keep_form_open(state: &mut TuiState, id: Uuid, message: String) {
    let open_form = match &mut state.overlay.overlay {
        Some(Overlay::Form(form)) => Some(form),
        _ => state.overlay.hidden_form.as_mut(),
    };
    match open_form.filter(|form: &&mut FormState| form.decision_id == id) {
        Some(form) => {
            form.error = message;
            form.resolving = false;
        }
        None => state.set_toast(message, ToastKind::Error),
    }
}
