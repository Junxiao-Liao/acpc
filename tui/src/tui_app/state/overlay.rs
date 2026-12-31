use std::collections::HashMap;

use acpc_protocol::elicitation::ElicitationCard;
use uuid::Uuid;

use crate::tui_app::form_state::FormState;
use crate::tui_app::overlay_state::Overlay;
use crate::tui_app::state::pending_approvals::PendingApprovals;
use crate::tui_app::tiers_state::TiersScreen;

pub(crate) struct DecisionSubject {
    pub text: String,
    pub web_for_research: bool,
}

#[derive(Default)]
pub(crate) struct OverlayState {
    pub overlay: Option<Overlay>,
    pub approvals: PendingApprovals,
    pub pending_forms: Vec<ElicitationCard>,
    pub decision_subjects: HashMap<Uuid, DecisionSubject>,
    pub form_minimized: bool,
    pub hidden_form: Option<FormState>,
    pub closed_tiers: Option<Box<TiersScreen>>,
}

impl OverlayState {
    pub(crate) fn close_screens_of_old_session(&mut self) {
        self.hidden_form = None;
        self.overlay = self.overlay.take().filter(|overlay| {
            !matches!(
                overlay,
                Overlay::ModePicker { .. }
                    | Overlay::Form(_)
                    | Overlay::WorkerInspector { .. }
                    | Overlay::Board(_)
                    | Overlay::SideQuestion(_)
                    | Overlay::Tree(_)
            )
        });
    }

    pub(crate) const fn form_waits_for_the_user(&self) -> bool {
        !self.pending_forms.is_empty() && (self.form_minimized || self.overlay.is_some())
    }

    pub(crate) fn close_form(&mut self, decision_id: Uuid) {
        self.pending_forms
            .retain(|card| card.decision_id != decision_id);
        if self.pending_forms.is_empty() {
            self.form_minimized = false;
        }
        self.hidden_form
            .take_if(|form| form.decision_id == decision_id);
        self.overlay.take_if(
            |overlay| matches!(overlay, Overlay::Form(form) if form.decision_id == decision_id),
        );
    }

    pub(crate) fn hide_open_form(&mut self) {
        self.overlay = match self.overlay.take() {
            Some(Overlay::Form(form)) => {
                self.hidden_form = Some(form);
                self.form_minimized = true;
                None
            }
            other => other,
        };
    }

    pub(crate) fn reveal_hidden_form(&mut self, decision_id: Uuid) -> bool {
        let Some(mut form) = self
            .hidden_form
            .take()
            .filter(|form| form.decision_id == decision_id)
        else {
            return false;
        };
        form.note_opened_by_user();
        self.overlay = Some(Overlay::Form(form));
        true
    }
}
