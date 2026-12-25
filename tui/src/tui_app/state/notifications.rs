use std::time::{Duration, Instant};

use crate::remote_bridge::BridgeStatus;
use crate::tui_app::background::PendingOp;
use crate::tui_app::state::{TranscriptItem, TuiState};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ToastKind {
    Info,
    Success,
    Error,
}

pub(crate) struct Toast {
    pub message: String,
    pub kind: ToastKind,
    pub expires_at: Instant,
}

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

impl NotificationState {
    pub(crate) fn show_bridge_status(&mut self, status: Option<BridgeStatus>) -> bool {
        let shown = (
            self.bridge_active,
            self.bridge_reconnecting,
            self.bridge_auth_failed,
        );
        let current = (
            status == Some(BridgeStatus::Connected),
            status == Some(BridgeStatus::Reconnecting),
            status == Some(BridgeStatus::AuthFailed),
        );
        (
            self.bridge_active,
            self.bridge_reconnecting,
            self.bridge_auth_failed,
        ) = current;
        shown != current
    }
}

pub(crate) fn on_one_line(message: &str) -> String {
    message.split_whitespace().collect::<Vec<_>>().join(" ")
}

impl TuiState {
    pub(crate) fn set_toast(&mut self, message: impl Into<String>, kind: ToastKind) {
        let message = message.into();
        if kind == ToastKind::Error {
            self.keep_error_in_transcript(&message);
        }
        self.notifications.toast = Some(Toast {
            message: on_one_line(&message),
            kind,
            expires_at: Instant::now() + Duration::from_secs(4),
        });
    }

    pub(crate) fn show_lasting_error(&mut self, message: String) {
        self.keep_error_in_transcript(&message);
        self.notifications.notice = on_one_line(&message);
    }

    fn keep_error_in_transcript(&mut self, message: &str) {
        let already_last = matches!(
            self.streaming.transcript.last(),
            Some(TranscriptItem::System(last)) if last == message
        );
        if !already_last {
            self.streaming
                .transcript
                .push(TranscriptItem::System(message.to_owned()));
            self.bump_transcript();
        }
    }

    pub(crate) fn prune_expired_toast(&mut self) -> bool {
        if self
            .notifications
            .toast
            .as_ref()
            .is_some_and(|toast| Instant::now() >= toast.expires_at)
        {
            self.notifications.toast = None;
            return true;
        }
        false
    }
}
