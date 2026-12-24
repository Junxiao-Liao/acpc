use std::collections::HashMap;
use std::time::Instant;

use acpc_protocol::approvals::PermissionCard;
use acpc_protocol::elicitation::ElicitationCard;
use uuid::Uuid;

use crate::tui_app::overlay_state::Overlay;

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
}
