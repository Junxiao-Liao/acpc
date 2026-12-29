use std::time::Duration;

use acpc_core::LocalEventStore;
use rust_i18n::t;

use crate::remote_bridge::LiveBridge;
use crate::strings::app;
use crate::tui_app::history_view::{clear_to_disconnected_draft, prepend_older_page};
use crate::tui_app::session_ops::ActiveSession;
use crate::tui_app::state::session::NextSession;
use crate::tui_app::state::{RenderMetrics, ToastKind, TranscriptItem, TuiState};

pub(crate) const STOPPING_IS_AWAITED_FOR: Duration = Duration::from_secs(1);
const TASK_CHARACTERS: usize = 50;

pub(crate) async fn replace_with_disconnected_new(
    active: &mut Option<ActiveSession>,
    bridge: &mut Option<LiveBridge>,
    store: &LocalEventStore,
    state: &mut TuiState,
) {
    state.cancel_launch();
    state.return_queued_prompts();
    let stopped = leave_session(active, bridge, store, state).await;
    clear_to_disconnected_draft(state);
    let notice = with_stopped_task(t!(app::NEW_LOCAL_CONVERSATION).into_owned(), stopped);
    state.set_toast(notice, ToastKind::Info);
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

pub(crate) async fn may_leave(
    active: Option<&ActiveSession>,
    state: &mut TuiState,
    next: NextSession,
) -> bool {
    let confirmed = state.session.asked_to_leave_for.take() == Some(next);
    if confirmed || !is_busy(active).await {
        return true;
    }
    state.session.asked_to_leave_for = Some(next);
    state.set_toast(
        t!(app::STILL_WORKING, task = running_task(state)),
        ToastKind::RefusedInput,
    );
    false
}

pub(crate) async fn leave_session(
    active: &mut Option<ActiveSession>,
    bridge: &mut Option<LiveBridge>,
    store: &LocalEventStore,
    state: &mut TuiState,
) -> Option<String> {
    let (left, stopped_task) = detach_session(active, bridge, state).await?;
    left.leave(store, STOPPING_IS_AWAITED_FOR).await;
    stopped_task
}

pub(crate) async fn leave_session_in_background(
    active: &mut Option<ActiveSession>,
    bridge: &mut Option<LiveBridge>,
    state: &mut TuiState,
) -> Option<String> {
    let (left, stopped_task) = detach_session(active, bridge, state).await?;
    state.session.stopping_session = Some(left.stop_in_background());
    stopped_task
}

async fn detach_session(
    active: &mut Option<ActiveSession>,
    bridge: &mut Option<LiveBridge>,
    state: &mut TuiState,
) -> Option<(ActiveSession, Option<String>)> {
    if let Some(old_bridge) = bridge.take() {
        old_bridge.cancel.cancel();
    }
    let was_busy = is_busy(active.as_ref()).await;
    let left = active.take()?;
    state.return_waiting_prompts();
    Some((left, was_busy.then(|| running_task(state))))
}

pub(crate) fn with_stopped_task(notice: String, stopped: Option<String>) -> String {
    match stopped {
        Some(task) => t!(app::TASK_STOPPED, notice = notice, task = task).into_owned(),
        None => notice,
    }
}

async fn is_busy(active: Option<&ActiveSession>) -> bool {
    match active {
        Some(live) => !live.live.is_idle().await,
        None => false,
    }
}

fn running_task(state: &TuiState) -> String {
    let mut latest = state.streaming.transcript.iter().rev();
    let text = latest
        .find_map(|row| match row {
            TranscriptItem::User(text) => Some(text.as_str()),
            _ => None,
        })
        .unwrap_or_default();
    let line = text.lines().next().unwrap_or_default();
    let Some((end, _)) = line.char_indices().nth(TASK_CHARACTERS) else {
        return line.to_owned();
    };
    let start = line.get(..end).unwrap_or(line);
    let words = start.rsplit_once(char::is_whitespace);
    format!("{}…", words.map_or(start, |(words, _)| words))
}
