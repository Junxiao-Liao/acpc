use acpc_core::LocalEventStore;
use tokio::sync::mpsc;
use uuid::Uuid;

use crate::remote_bridge::LiveBridge;
use crate::tui_app::background::{BgResult, PendingOpKind, spawn_load_history};
use crate::tui_app::history_view::{
    apply_latest_page, clear_to_disconnected_draft, prepend_older_page,
};
use crate::tui_app::session_ops::ActiveSession;
use crate::tui_app::state::{RenderMetrics, ToastKind, TuiState};

pub async fn replace_with_saved_history(
    active: &mut Option<ActiveSession>,
    bridge: &mut Option<LiveBridge>,
    store: &LocalEventStore,
    state: &mut TuiState,
    id: Uuid,
    bg_tx: &mpsc::UnboundedSender<BgResult>,
) {
    if busy_active(active).await {
        busy_toast(state);
        return;
    }
    shutdown_replacement(active, bridge, state).await;
    let harness = state
        .cached_sessions
        .iter()
        .find(|item| item.id == id)
        .and_then(|item| item.harness.clone())
        .unwrap_or_else(|| state.harness.clone());
    state.reset_for_session(id, harness, Default::default());
    state.session_connected = false;
    let (op_id, _) =
        state.start_pending_op(PendingOpKind::LoadingHistory, "Loading saved history...");
    spawn_load_history(op_id, store.clone(), id, bg_tx.clone());
}

pub async fn replace_with_disconnected_import(
    active: &mut Option<ActiveSession>,
    bridge: &mut Option<LiveBridge>,
    state: &mut TuiState,
) -> bool {
    if busy_active(active).await {
        busy_toast(state);
        return false;
    }
    shutdown_replacement(active, bridge, state).await;
    clear_to_disconnected_draft(state);
    true
}

pub async fn replace_with_disconnected_new(
    active: &mut Option<ActiveSession>,
    bridge: &mut Option<LiveBridge>,
    state: &mut TuiState,
) -> bool {
    if busy_active(active).await {
        busy_toast(state);
        return false;
    }
    shutdown_replacement(active, bridge, state).await;
    clear_to_disconnected_draft(state);
    state.set_toast(
        "New local conversation; connect on first send or /connect.",
        ToastKind::Info,
    );
    true
}

pub async fn load_older_history(
    store: &LocalEventStore,
    state: &mut TuiState,
    metrics: &RenderMetrics,
) {
    let Some((id, before)) = state
        .logical_session_id
        .zip(state.session_history.oldest_floor())
    else {
        return;
    };
    if before <= 1 || state.session_history.loading_older {
        return;
    }
    state.session_history.loading_older = true;
    let old_top = state.transcript_top(metrics);
    let was_following = state.follow_tail;
    let old_total = metrics.total_lines;
    let viewport = metrics.transcript_area.height as usize;
    let width = metrics.transcript_area.width.max(12) as usize;
    match store.history_page(id, Some(before)).await {
        Ok(page) => {
            if let Err(error) = prepend_older_page(state, page) {
                state.set_toast(format!("Older history rejected: {error}"), ToastKind::Error);
            } else {
                let (lines, _) =
                    crate::tui_app::render_transcript::measure_transcript_lines(state, width);
                let added = lines.len().saturating_sub(old_total);
                if !was_following {
                    let max_scroll = lines.len().saturating_sub(viewport);
                    state.scroll_top = old_top.saturating_add(added).min(max_scroll);
                }
            }
        }
        Err(error) => state.set_toast(format!("Older history failed: {error}"), ToastKind::Error),
    }
    state.session_history.loading_older = false;
}

pub async fn jump_latest_history(store: &LocalEventStore, state: &mut TuiState) {
    let Some(id) = state.logical_session_id else {
        return;
    };
    match store.history_page(id, None).await {
        Ok(page) => {
            apply_latest_page(state, page);
            state.scroll_transcript_bottom();
        }
        Err(error) => state.set_toast(format!("Latest history failed: {error}"), ToastKind::Error),
    }
}

pub async fn busy_active(active: &Option<ActiveSession>) -> bool {
    match active.as_ref() {
        Some(live) => !live.live.is_idle().await,
        None => false,
    }
}

pub fn busy_toast(state: &mut TuiState) {
    state.set_toast(
        "Wait for active and queued turns or cancel them first.",
        ToastKind::Info,
    );
}

pub async fn shutdown_replacement(
    active: &mut Option<ActiveSession>,
    bridge: &mut Option<LiveBridge>,
    state: &mut TuiState,
) {
    if let Some(old) = active.take() {
        old.shutdown().await;
    }
    if let Some(old_bridge) = bridge.take() {
        old_bridge.cancel.cancel();
        state.bridge_active = false;
    }
}
