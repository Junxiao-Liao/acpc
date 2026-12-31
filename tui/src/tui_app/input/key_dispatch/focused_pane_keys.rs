use crossterm::event::{KeyCode, KeyEvent};

use crate::tui_app::board_view::open_board;
use crate::tui_app::input::UiAction;
use crate::tui_app::input::pointer_folds::toggle_transcript_item;
use crate::tui_app::line_focus::{FocusStep, ShownLines};
use crate::tui_app::overlay_state::Overlay;
use crate::tui_app::pointer_clicks::open_worker_inspector;
use crate::tui_app::research_view::open_research;
use crate::tui_app::state::{FocusedTranscriptItem, RenderMetrics, TuiState, WorkersFocus};
use crate::tui_app::workers_rows::WorkersRow;

pub(super) fn handle_transcript_item_key(
    state: &mut TuiState,
    key: KeyEvent,
    metrics: &RenderMetrics,
) -> Option<UiAction> {
    let focused = state.streaming.focused_transcript_item.clone()?;
    if let Some(step) = FocusStep::of_key(key.code) {
        let shown = shown_transcript(state, metrics);
        let at_start = shown.top == 0;
        match shown.after_step(Some(&focused), step) {
            Some(moved) => {
                state.scroll_transcript_to(moved.top, metrics);
                state.streaming.focused_transcript_item = moved.focused;
            }
            None => leave_transcript(state, metrics),
        }
        let backwards = matches!(
            step,
            FocusStep::Up | FocusStep::Page(..0) | FocusStep::First
        );
        let loads_older = backwards && at_start && state.session.session_history.can_load_older();
        return Some(if loads_older {
            UiAction::LoadOlderHistory
        } else {
            UiAction::None
        });
    }
    match key.code {
        KeyCode::Enter => open_transcript_item(state, &focused, metrics),
        KeyCode::Esc => leave_transcript(state, metrics),
        KeyCode::Right if state.workers_pane_visible() => state.focus_workers_list(),
        KeyCode::Left | KeyCode::Right => {}
        KeyCode::Char(_) | KeyCode::Backspace | KeyCode::Delete => {
            leave_transcript(state, metrics);
            return None;
        }
        _ => return None,
    }
    Some(UiAction::None)
}

pub(super) fn toggle_transcript_focus(state: &mut TuiState, metrics: &RenderMetrics) {
    if state.streaming.focused_transcript_item.is_some() {
        leave_transcript(state, metrics);
        return;
    }
    if let Some(moved) = shown_transcript(state, metrics).last_shown_item() {
        state.unfocus_workers();
        state.scroll_transcript_to(moved.top, metrics);
        state.streaming.focused_transcript_item = moved.focused;
    }
}

fn shown_transcript<'a>(state: &TuiState, metrics: &'a RenderMetrics) -> ShownLines<'a> {
    ShownLines::new(
        &metrics.transcript_cache.lines,
        state.transcript_top(metrics),
        metrics.transcript_area.height as usize,
    )
}

fn open_transcript_item(
    state: &mut TuiState,
    item: &FocusedTranscriptItem,
    metrics: &RenderMetrics,
) {
    match item {
        FocusedTranscriptItem::Worker(session_id) => open_worker_inspector(state, session_id),
        FocusedTranscriptItem::Board(name) => open_board(state, name),
        FocusedTranscriptItem::Research(turn_id) => open_research(state, *turn_id),
        _ => {
            state.viewport.scroll_top = shown_transcript(state, metrics).top_with(item);
            state.viewport.follow_tail = false;
            toggle_transcript_item(state, item);
        }
    }
}

fn leave_transcript(state: &mut TuiState, metrics: &RenderMetrics) {
    state.streaming.focused_transcript_item = None;
    state.scroll_transcript_to(state.transcript_top(metrics), metrics);
}

pub(super) fn handle_workers_key(
    state: &mut TuiState,
    key: KeyEvent,
    metrics: &RenderMetrics,
) -> Option<UiAction> {
    match state.streaming.workers_focus {
        WorkersFocus::None => None,
        WorkersFocus::Badge => handle_workers_badge_key(state, key),
        WorkersFocus::List => handle_workers_list_key(state, key, metrics),
    }
}

fn handle_workers_badge_key(state: &mut TuiState, key: KeyEvent) -> Option<UiAction> {
    match key.code {
        KeyCode::Up | KeyCode::Esc => state.unfocus_workers(),
        KeyCode::Enter | KeyCode::Down => state.focus_workers_list(),
        KeyCode::Char(_) | KeyCode::Backspace | KeyCode::Delete => {
            state.unfocus_workers();
            return None;
        }
        _ => {}
    }
    Some(UiAction::None)
}

fn handle_workers_list_key(
    state: &mut TuiState,
    key: KeyEvent,
    metrics: &RenderMetrics,
) -> Option<UiAction> {
    match key.code {
        KeyCode::Up => state.move_workers_selection(-1),
        KeyCode::Down => state.move_workers_selection(1),
        KeyCode::PageUp => state.move_workers_selection(-5),
        KeyCode::PageDown => state.move_workers_selection(5),
        KeyCode::Home => state.move_workers_selection(isize::MIN / 2),
        KeyCode::End => state.move_workers_selection(isize::MAX / 2),
        KeyCode::Enter => {
            state.overlay.overlay = state.selected_workers_row().map(|row| match row {
                WorkersRow::Board(name) => Overlay::board(name),
                WorkersRow::Worker(worker) => Overlay::worker_inspector(worker),
            });
        }
        KeyCode::Left => toggle_transcript_focus(state, metrics),
        KeyCode::Esc => state.unfocus_workers(),
        KeyCode::Char(_) | KeyCode::Backspace | KeyCode::Delete => {
            state.unfocus_workers();
            return None;
        }
        _ => {}
    }
    Some(UiAction::None)
}
