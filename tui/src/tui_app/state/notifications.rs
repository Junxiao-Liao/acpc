use std::time::Instant;

use crate::tui_app::background::PendingOp;
use crate::tui_app::state::core::Toast;

pub(crate) struct NotificationState {
    pub notice: String,
    pub toast: Option<Toast>,
    pub pending_op: Option<PendingOp>,
    pub next_op_id: u64,
    pub last_ctrl_c: Option<Instant>,
    pub bridge_active: bool,
    pub bridge_reconnecting: bool,
    pub bridge_auth_failed: bool,
    pub usage_summary: String,
}

impl Default for NotificationState {
    fn default() -> Self {
        Self {
            notice: String::new(),
            toast: None,
            pending_op: None,
            next_op_id: 1,
            last_ctrl_c: None,
            bridge_active: false,
            bridge_reconnecting: false,
            bridge_auth_failed: false,
            usage_summary: String::new(),
        }
    }
}
