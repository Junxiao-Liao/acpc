use std::time::{Duration, Instant};

use rust_i18n::t;

use crate::remote_bridge::BridgeStatus;
use crate::strings::{bridge, overlays};
use crate::tui_app::background::PendingOp;
use crate::tui_app::overlay_state::Overlay;
use crate::tui_app::state::{TranscriptItem, TuiState, Usage};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ToastKind {
    Info,
    Success,
    Error,
    RefusedInput,
}

pub(crate) struct Toast {
    pub message: String,
    pub kind: ToastKind,
    pub expires_at: Option<Instant>,
}

pub(crate) struct NotificationState {
    pub notice: String,
    pub toast: Option<Toast>,
    pub pending_op: Option<PendingOp>,
    pub launch: Option<PendingOp>,
    pub next_op_id: u64,
    pub last_ctrl_c: Option<Instant>,
    pub tree_escape_until: Option<Instant>,
    pub bridge: Option<BridgeStatus>,
    pub storage_problem: Option<String>,
    pub usage: Usage,
}

impl Default for NotificationState {
    fn default() -> Self {
        Self {
            notice: String::new(),
            toast: None,
            pending_op: None,
            launch: None,
            next_op_id: 1,
            last_ctrl_c: None,
            tree_escape_until: None,
            bridge: None,
            storage_problem: None,
            usage: Usage::default(),
        }
    }
}

pub(crate) fn on_one_line(message: &str) -> String {
    message.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn shown_for(message: &str, kind: ToastKind) -> Option<Duration> {
    let extra_characters = message.chars().count().saturating_sub(60) as u64;
    match kind {
        ToastKind::RefusedInput => None,
        ToastKind::Error => Some(Duration::from_secs(4)),
        ToastKind::Info | ToastKind::Success => {
            Some(Duration::from_secs(4 + extra_characters.div_ceil(15)))
        }
    }
}

impl TuiState {
    pub(crate) fn show_bridge_status(&mut self, status: Option<BridgeStatus>) -> bool {
        if self.notifications.bridge == status {
            return false;
        }
        match &status {
            Some(BridgeStatus::CannotConnect(reason)) => self.set_toast(
                t!(bridge::NOT_CONNECTED_YET, error = reason),
                ToastKind::Error,
            ),
            Some(BridgeStatus::AuthFailed) => {
                self.set_toast(t!(bridge::TOKEN_REFUSED), ToastKind::Error);
            }
            Some(BridgeStatus::Closed) => {
                self.set_toast(t!(bridge::CLOSED_BY_SERVER), ToastKind::Info);
            }
            Some(
                BridgeStatus::Connecting | BridgeStatus::Connected | BridgeStatus::Reconnecting,
            )
            | None => {}
        }
        if let Some(Overlay::Bridge(ov)) = self.overlay.overlay.as_mut() {
            ov.status.clone_from(&status);
        }
        self.notifications.bridge = status;
        true
    }

    pub(crate) fn show_storage_problem(&mut self, problem: Option<String>) -> bool {
        let changed = self.notifications.storage_problem != problem;
        self.notifications.storage_problem = problem;
        changed
    }

    pub(crate) fn offer_tree_on_next_escape(&mut self) {
        self.set_toast(t!(overlays::TREE_ESCAPE_AGAIN), ToastKind::Info);
        let hint = self.notifications.toast.as_ref();
        self.notifications.tree_escape_until = hint.and_then(|toast| toast.expires_at);
    }

    pub(crate) fn take_tree_escape_offer(&mut self) -> bool {
        let Some(until) = self.notifications.tree_escape_until.take() else {
            return false;
        };
        let hint = t!(overlays::TREE_ESCAPE_AGAIN);
        self.notifications
            .toast
            .take_if(|toast| toast.message == hint);
        Instant::now() < until
    }

    pub(crate) fn set_toast(&mut self, message: impl Into<String>, kind: ToastKind) {
        let message = message.into();
        if kind == ToastKind::Error {
            self.keep_error_in_transcript(&message);
        }
        let message = on_one_line(&message);
        self.notifications.toast = Some(Toast {
            expires_at: shown_for(&message, kind).map(|time| Instant::now() + time),
            message,
            kind,
        });
    }

    pub(crate) fn close_refusal(&mut self) {
        self.notifications
            .toast
            .take_if(|toast| toast.kind == ToastKind::RefusedInput);
    }

    pub(crate) fn toast_beside_transcript(&self) -> Option<&Toast> {
        let toast = self.notifications.toast.as_ref()?;
        let already_in_sight = toast.kind == ToastKind::Error
            && self.viewport.follow_tail
            && matches!(
                self.streaming.transcript.last(),
                Some(TranscriptItem::Error(shown)) if on_one_line(shown) == toast.message
            );
        (!already_in_sight).then_some(toast)
    }

    pub(crate) fn show_lasting_error(&mut self, message: &str) {
        self.keep_error_in_transcript(message);
        self.notifications.notice = on_one_line(message);
    }

    fn keep_error_in_transcript(&mut self, message: &str) {
        if !self.last_row_says(message) {
            self.push_error(message);
            let shown_after = self.session.last_seq;
            self.session
                .session_history
                .remember_error(shown_after, message);
        }
    }

    pub(crate) fn prune_expired_toast(&mut self) -> bool {
        if self
            .notifications
            .toast
            .as_ref()
            .and_then(|toast| toast.expires_at)
            .is_some_and(|expires_at| Instant::now() >= expires_at)
        {
            self.notifications.toast = None;
            return true;
        }
        false
    }
}
