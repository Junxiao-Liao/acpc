use std::sync::Arc;

use acpc_core::EventSubscription;
use acpc_core::harness_login::HarnessLoginAttempt;
use acpc_protocol::capabilities::HarnessLoginStatus;
use acpc_protocol::events::SessionEvent;
use crossterm::event::Event as TermEvent;
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::{broadcast, mpsc};
use uuid::Uuid;

use crate::remote_bridge::{BridgeCommand, LiveBridge};
use crate::tui_app::overlay_state::Overlay;
use crate::tui_app::session_ops::ActiveSession;
use crate::tui_app::state::{ToastKind, TuiState};
use crate::tui_app::terminal_events::{WAITING_EVENTS, push_coalesced};

pub(super) fn drain_and_coalesce_events(
    first: TermEvent,
    events: &mut mpsc::Receiver<TermEvent>,
) -> Vec<TermEvent> {
    let mut batch = Vec::with_capacity(8);
    push_coalesced(&mut batch, first);
    while batch.len() < WAITING_EVENTS {
        let Ok(next) = events.try_recv() else {
            break;
        };
        push_coalesced(&mut batch, next);
    }
    batch
}

pub(super) async fn poll_login(
    attempt: &mut Option<HarnessLoginAttempt>,
    state: &mut TuiState,
) -> bool {
    let Some(active) = attempt.as_ref() else {
        return false;
    };
    let status = active.status();
    if status.finished() {
        *attempt = None;
    }
    if let Some(Overlay::Setup(setup)) = state.overlay.overlay.as_mut()
        && let Some((_, shown)) = setup.connect.login.as_mut()
    {
        let changed = *shown != status;
        *shown = status;
        return changed;
    }
    let (message, kind) = match status {
        HarnessLoginStatus::Succeeded { message } => (message, ToastKind::Success),
        HarnessLoginStatus::Failed { message } => (message, ToastKind::Error),
        _ => return false,
    };
    state.set_toast(message, kind);
    true
}

pub(super) async fn next_history_batch(
    subscription: &mut Option<(Uuid, EventSubscription)>,
) -> anyhow::Result<Arc<[SessionEvent]>> {
    match subscription {
        Some((_, subscription)) => subscription.next_batch().await,
        None => std::future::pending().await,
    }
}

pub(super) async fn auto_open_pending_form(
    active: Option<&ActiveSession>,
    state: &mut TuiState,
) -> bool {
    if state.overlay.pending_forms.is_empty() || state.overlay.form_waits_for_the_user() {
        return false;
    }
    crate::tui_app::session_ops::open_pending_form(active, state).await;
    let Some(Overlay::Form(form)) = &mut state.overlay.overlay else {
        return false;
    };
    form.note_opened_by_itself();
    true
}

pub(super) async fn next_decision_event(
    subscription: &mut Option<(Uuid, broadcast::Receiver<SessionEvent>)>,
) -> Result<SessionEvent, RecvError> {
    match subscription {
        Some((_, subscription)) => subscription.recv().await,
        None => std::future::pending().await,
    }
}

pub(super) async fn driver_failure(active: Option<&ActiveSession>) {
    match active {
        Some(active) => active.live.driver_failed().await,
        None => std::future::pending().await,
    }
}

pub(super) enum BridgeActivity {
    Command(BridgeCommand),
    StatusChanged,
}

pub(super) async fn next_bridge_activity(bridge: &mut Option<LiveBridge>) -> BridgeActivity {
    let Some(live) = bridge else {
        return std::future::pending().await;
    };
    tokio::select! {
        Some(command) = live.commands.recv() => BridgeActivity::Command(command),
        Ok(()) = live.status.changed() => BridgeActivity::StatusChanged,
        else => std::future::pending().await,
    }
}
