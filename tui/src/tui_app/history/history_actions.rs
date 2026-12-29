use acpc_core::LocalEventStore;
use acpc_protocol::history::HistoryPage;
use rust_i18n::t;
use uuid::Uuid;

use crate::remote_bridge::LiveBridge;
use crate::strings::app;
use crate::tui_app::actions::IdleActionContext;
use crate::tui_app::history_view::{clear_to_disconnected_draft, prepend_older_page};
use crate::tui_app::render_transcript::measure_transcript_lines;
use crate::tui_app::session_ops::{
    ActiveSession, STOPPING_IS_AWAITED_FOR, SessionBgResult, stop_in_background,
};
use crate::tui_app::state::session::NextSession;
use crate::tui_app::state::{RenderMetrics, ToastKind, TranscriptItem, TuiState};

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

pub(crate) fn load_older_history(ctx: &mut IdleActionContext<'_>) {
    let history = &mut ctx.state.session.session_history;
    let oldest = history.oldest_floor().filter(|_| history.can_load_older());
    let Some((session, before)) = ctx.state.session.logical_session_id.zip(oldest) else {
        return;
    };
    ctx.state.session.session_history.loading_older = true;
    let (store, results) = (ctx.store.clone(), ctx.sess_tx.clone());
    tokio::spawn(async move {
        let page = store.history_page(session, Some(before)).await;
        let page = page.map_err(|error| error.to_string());
        let _ = results.send(SessionBgResult::OlderHistory { session, page });
    });
}

pub(crate) fn show_older_history(
    state: &mut TuiState,
    metrics: &RenderMetrics,
    session: Uuid,
    page: Result<HistoryPage, String>,
) {
    let was_asked_for = state.session.logical_session_id == Some(session)
        && std::mem::take(&mut state.session.session_history.loading_older);
    if !was_asked_for {
        return;
    }
    let old_top = state.transcript_top(metrics);
    let shown = match page {
        Ok(page) => prepend_older_page(state, page)
            .map_err(|error| t!(app::OLDER_HISTORY_REJECTED, error = error).into_owned()),
        Err(error) => Err(t!(app::OLDER_HISTORY_FAILED, error = error).into_owned()),
    };
    if let Err(message) = shown {
        state.set_toast(message, ToastKind::Error);
    } else if !state.viewport.follow_tail {
        let viewport = usize::from(metrics.transcript_area.height);
        let width = usize::from(metrics.transcript_area.width.max(12));
        let (lines, _) = measure_transcript_lines(state, width);
        let added = lines.len().saturating_sub(metrics.total_lines);
        let max_scroll = lines.len().saturating_sub(viewport);
        state.viewport.scroll_top = old_top.saturating_add(added).min(max_scroll);
    }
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
    if let Some(old_bridge) = bridge.take() {
        old_bridge.cancel.cancel();
    }
    let was_busy = is_busy(active.as_ref()).await;
    let left = active.take()?;
    state.session.mode_change = None;
    state.return_waiting_prompts();
    let store = store.clone();
    stop_in_background(state, async move {
        left.leave(&store, STOPPING_IS_AWAITED_FOR).await;
    });
    was_busy.then(|| running_task(state))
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
