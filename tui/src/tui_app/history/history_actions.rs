use acpc_core::LocalEventStore;

use rust_i18n::t;

use crate::remote_bridge::LiveBridge;
use crate::strings::app;
use crate::tui_app::history_view::{
    apply_latest_page, clear_to_disconnected_draft, prepend_older_page,
};
use crate::tui_app::session_ops::ActiveSession;
use crate::tui_app::state::{RenderMetrics, ToastKind, TuiState};

pub(crate) async fn replace_with_disconnected_new(
    active: &mut Option<ActiveSession>,
    bridge: &mut Option<LiveBridge>,
    state: &mut TuiState,
) -> bool {
    if busy_active(active).await {
        busy_toast(state);
        return false;
    }
    if state.pending_op_blocks_launch() {
        state.cancel_pending_op();
    }
    state.return_queued_prompts();
    shutdown_replacement(active, bridge).await;
    clear_to_disconnected_draft(state);
    state.set_toast(
        t!(app::NEW_LOCAL_CONVERSATION).into_owned(),
        ToastKind::Info,
    );
    true
}

pub(crate) async fn load_older_history(
    store: &LocalEventStore,
    state: &mut TuiState,
    metrics: &RenderMetrics,
) {
    let Some((id, before)) = state
        .session
        .logical_session_id
        .zip(state.session.session_history.oldest_floor())
    else {
        return;
    };
    if before <= 1 || state.session.session_history.loading_older {
        return;
    }
    state.session.session_history.loading_older = true;
    let old_top = state.transcript_top(metrics);
    let was_following = state.viewport.follow_tail;
    let old_total = metrics.total_lines;
    let viewport = metrics.transcript_area.height as usize;
    let width = metrics.transcript_area.width.max(12) as usize;
    match store.history_page(id, Some(before)).await {
        Ok(page) => {
            if let Err(error) = prepend_older_page(state, page) {
                state.set_toast(
                    t!(app::OLDER_HISTORY_REJECTED, error = error).into_owned(),
                    ToastKind::Error,
                );
            } else {
                let (lines, _) =
                    crate::tui_app::render_transcript::measure_transcript_lines(state, width);
                let added = lines.len().saturating_sub(old_total);
                if !was_following {
                    let max_scroll = lines.len().saturating_sub(viewport);
                    state.viewport.scroll_top = old_top.saturating_add(added).min(max_scroll);
                }
            }
        }
        Err(error) => state.set_toast(
            t!(app::OLDER_HISTORY_FAILED, error = error).into_owned(),
            ToastKind::Error,
        ),
    }
    state.session.session_history.loading_older = false;
}

pub(crate) async fn jump_latest_history(store: &LocalEventStore, state: &mut TuiState) {
    let Some(id) = state.session.logical_session_id else {
        return;
    };
    match store.history_page(id, None).await {
        Ok(page) => {
            apply_latest_page(state, page);
            state.scroll_transcript_bottom();
        }
        Err(error) => state.set_toast(
            t!(app::LATEST_HISTORY_FAILED, error = error).into_owned(),
            ToastKind::Error,
        ),
    }
}

pub(crate) async fn busy_active(active: &Option<ActiveSession>) -> bool {
    match active.as_ref() {
        Some(live) => !live.live.is_idle().await,
        None => false,
    }
}

pub(crate) fn busy_toast(state: &mut TuiState) {
    state.set_toast(t!(app::WAIT_FOR_TURNS).into_owned(), ToastKind::Info);
}

async fn shutdown_replacement(active: &mut Option<ActiveSession>, bridge: &mut Option<LiveBridge>) {
    if let Some(old) = active.take() {
        old.shutdown().await;
    }
    if let Some(old_bridge) = bridge.take() {
        old_bridge.cancel.cancel();
    }
}
