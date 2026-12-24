use acpc_protocol::approvals::DecisionAcknowledgment;
use acpc_protocol::elicitation::FormDecision;
use uuid::Uuid;

use rust_i18n::t;

use crate::strings::app;
use crate::tui_app::overlay_state::Overlay;
use crate::tui_app::session_ops::ActiveSession;
use crate::tui_app::state::{ToastKind, TuiState};

fn invalid_message() -> std::borrow::Cow<'static, str> {
    t!(app::FORM_INVALID_ANSWER)
}

pub(crate) async fn resolve_form(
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
                let message = invalid_message().into_owned();
                if let Some(Overlay::Form(form)) = &mut state.overlay.overlay
                    && form.decision_id == id
                {
                    form.error = message.clone();
                    form.resolving = false;
                }
                state.notifications.notice = message;
            }
            Ok(DecisionAcknowledgment::Resolved | DecisionAcknowledgment::AlreadyResolved) => {
                if state.notifications.notice == invalid_message() {
                    state.notifications.notice.clear();
                }
                state
                    .overlay
                    .pending_forms
                    .retain(|card| card.decision_id != id);
                if state.overlay.pending_forms.is_empty() {
                    state.overlay.form_minimized = false;
                }
                if let Some(Overlay::Form(form)) = &state.overlay.overlay
                    && form.decision_id == id
                {
                    state.overlay.overlay = None;
                }
            }
            Ok(DecisionAcknowledgment::Unknown) => {
                let message = t!(app::FORM_NO_LONGER_ACTIVE).into_owned();
                if let Some(Overlay::Form(form)) = &mut state.overlay.overlay
                    && form.decision_id == id
                {
                    form.error = message.clone();
                    form.resolving = false;
                }
                state.notifications.notice = message;
            }
            Err(error) => {
                let message = t!(app::FORM_RESOLUTION_FAILED, error = error).into_owned();
                if let Some(Overlay::Form(form)) = &mut state.overlay.overlay
                    && form.decision_id == id
                {
                    form.error = message.clone();
                    form.resolving = false;
                }
                state.set_toast(message, ToastKind::Error);
            }
        }
    } else {
        let message = t!(app::FORM_NO_LIVE_CONNECTION).into_owned();
        if let Some(Overlay::Form(form)) = &mut state.overlay.overlay
            && form.decision_id == id
        {
            form.error = message.clone();
            form.resolving = false;
        }
        state.set_toast(message, ToastKind::Error);
    }
    if !invalid
        && state.overlay.pending_forms.len() <= 1
        && state.notifications.notice == t!(app::FORM_INPUT_REQUIRED)
    {
        state.notifications.notice.clear();
    }
}
