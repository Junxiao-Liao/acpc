use std::collections::HashMap;
use std::time::Instant;

use acpc_protocol::approvals::PermissionCard;
use acpc_protocol::elicitation::ElicitationCard;
use uuid::Uuid;

use crate::tui_app::form_state::FormState;
use crate::tui_app::overlay_state::Overlay;
use crate::tui_app::tiers_state::TiersScreen;

#[derive(Default)]
pub(crate) struct OverlayState {
    pub overlay: Option<Overlay>,
    pub pending_permissions: Vec<PermissionCard>,
    pub approval_selected: usize,
    pub approval_scroll: usize,
    pub approval_shown_at: Option<Instant>,
    pub pending_forms: Vec<ElicitationCard>,
    pub form_cards: HashMap<Uuid, String>,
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
                    | Overlay::Tree(_)
            )
        });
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
        form.opened_at = Instant::now();
        self.overlay = Some(Overlay::Form(form));
        true
    }
}
