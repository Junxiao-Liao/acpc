use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::focused_pane_keys::toggle_transcript_focus;
use crate::tui_app::composer_commands::{dispatch_composer_line, record_prompt_history};
use crate::tui_app::input::UiAction;
use crate::tui_app::research_view::open_lowest_visible_research;
use crate::tui_app::state::{RenderMetrics, TuiState};

pub(super) fn handle_control_key(state: &mut TuiState, key: KeyEvent) -> UiAction {
    match key.code {
        KeyCode::Char('o') => state.toggle_transcript_detail(),
        KeyCode::Char('f') => return UiAction::OpenFormOverlay,
        KeyCode::Left => state.composer.editor.move_word_left(),
        KeyCode::Right => state.composer.editor.move_word_right(),
        KeyCode::Home => state.composer.editor.set_cursor(0),
        KeyCode::End => state.composer.editor.move_document_end(),
        KeyCode::Backspace | KeyCode::Char('w') => delete_word_back(state),
        KeyCode::Char('h') => {
            state.composer.editor.backspace();
            reset_popup_selections(state);
        }
        KeyCode::Delete => delete_word_forward(state),
        KeyCode::Char('z') if key.modifiers.contains(KeyModifiers::SHIFT) => redo_edit(state),
        KeyCode::Char('z') => {
            state.composer.editor.undo();
            state.composer.slash_selected = 0;
        }
        KeyCode::Char('Z' | 'y') => redo_edit(state),
        _ => {}
    }
    UiAction::None
}

pub(super) fn handle_alt_key(
    state: &mut TuiState,
    key: KeyEvent,
    metrics: &RenderMetrics,
) -> UiAction {
    match key.code {
        KeyCode::Char('t' | 'T') => toggle_transcript_focus(state, metrics),
        KeyCode::Char('w' | 'W') => state.toggle_workers_focus(),
        KeyCode::Left => state.composer.editor.move_word_left(),
        KeyCode::Right => state.composer.editor.move_word_right(),
        KeyCode::Backspace => delete_word_back(state),
        KeyCode::Delete | KeyCode::Char('d') => delete_word_forward(state),
        KeyCode::Enter => state.composer.editor.insert_char('\n'),
        _ => {}
    }
    UiAction::None
}

pub(super) fn handle_composer_key(
    state: &mut TuiState,
    key: KeyEvent,
    metrics: &RenderMetrics,
) -> UiAction {
    match key.code {
        KeyCode::BackTab => return UiAction::CycleMode,
        KeyCode::Tab if key.modifiers.contains(KeyModifiers::SHIFT) => return UiAction::CycleMode,
        KeyCode::Esc => return cancel_running_work(state),
        KeyCode::PageUp => return page_transcript_up(state, metrics),
        KeyCode::PageDown => state.scroll_transcript_by(metrics, 8),
        KeyCode::Home => return move_to_start(state, metrics),
        KeyCode::End => return move_to_end(state),
        KeyCode::Left => state.composer.editor.move_left(),
        KeyCode::Right => state.composer.editor.move_right(),
        KeyCode::Up => move_up_or_recall_older_prompt(state, metrics),
        KeyCode::Down => move_down_or_recall_newer_prompt(state, metrics),
        KeyCode::Enter if key.modifiers.contains(KeyModifiers::SHIFT) => {
            state.composer.editor.insert_char('\n');
        }
        KeyCode::Enter => return submit_draft(state, metrics),
        KeyCode::Backspace => {
            state.composer.editor.backspace();
            reset_popup_selections(state);
        }
        KeyCode::Delete => {
            state.composer.editor.delete();
            reset_popup_selections(state);
        }
        KeyCode::Char(ch) => {
            state.composer.editor.insert_char(ch);
            reset_popup_selections(state);
        }
        _ => {}
    }
    UiAction::None
}

fn delete_word_back(state: &mut TuiState) {
    state.composer.editor.delete_word_back();
    state.composer.slash_selected = 0;
}

fn delete_word_forward(state: &mut TuiState) {
    state.composer.editor.delete_word_forward();
    state.composer.slash_selected = 0;
}

fn redo_edit(state: &mut TuiState) {
    state.composer.editor.redo();
    state.composer.slash_selected = 0;
}

fn reset_popup_selections(state: &mut TuiState) {
    state.composer.slash_selected = 0;
    state.composer.file_popup_selected = 0;
}

fn cancel_running_work(state: &mut TuiState) -> UiAction {
    if state.focus_approval_over_draft() || state.cancel_launch() || state.cancel_pending_op() {
        return UiAction::None;
    }
    if state.session.active_turn.is_some() {
        UiAction::CancelTurn
    } else {
        escape_on_idle_input(state)
    }
}

fn escape_on_idle_input(state: &mut TuiState) -> UiAction {
    let has_conversation =
        state.session.stored_conversation().is_some() && !state.streaming.transcript.is_empty();
    if !state.composer.editor.is_empty() || !has_conversation {
        return UiAction::None;
    }
    if state.take_tree_escape_offer() {
        return UiAction::OpenTreeOverlay;
    }
    state.offer_tree_on_next_escape();
    UiAction::None
}

pub(super) fn page_transcript_up(state: &mut TuiState, metrics: &RenderMetrics) -> UiAction {
    state.scroll_transcript_by(metrics, -8);
    if !state.viewport.follow_tail
        && state.viewport.scroll_top == 0
        && state.session.session_history.can_load_older()
    {
        UiAction::LoadOlderHistory
    } else {
        UiAction::None
    }
}

fn move_to_start(state: &mut TuiState, metrics: &RenderMetrics) -> UiAction {
    if !state.composer.editor.is_empty() {
        state.composer.editor.move_line_start();
        return UiAction::None;
    }
    state.scroll_transcript_to(0, metrics);
    if state.session.session_history.can_load_older() {
        UiAction::LoadOlderHistory
    } else {
        UiAction::None
    }
}

fn move_to_end(state: &mut TuiState) -> UiAction {
    if !state.composer.editor.is_empty() {
        state.composer.editor.move_line_end();
        return UiAction::None;
    }
    state.scroll_transcript_bottom();
    UiAction::None
}

fn move_up_or_recall_older_prompt(state: &mut TuiState, metrics: &RenderMetrics) {
    if state
        .composer
        .editor
        .move_up(metrics.screen_area.width as usize)
    {
        return;
    }
    let Some(last) = state.composer.history.len().checked_sub(1) else {
        return;
    };
    let older = state
        .composer
        .history_index
        .map_or(last, |index| index.saturating_sub(1));
    if state.composer.history_index.is_none() {
        state.composer.draft_before_history = state.composer.editor.text().to_owned();
    }
    state.composer.history_index = Some(older);
    if let Some(prompt) = state.composer.history.get(older) {
        state.composer.editor.set_text(prompt.clone());
    }
}

fn move_down_or_recall_newer_prompt(state: &mut TuiState, metrics: &RenderMetrics) {
    if state
        .composer
        .editor
        .move_down(metrics.screen_area.width as usize)
    {
        return;
    }
    let Some(index) = state.composer.history_index else {
        if state.workers_pane_visible() {
            state.focus_workers_badge();
        }
        return;
    };
    if let Some(prompt) = state.composer.history.get(index + 1) {
        state.composer.history_index = Some(index + 1);
        state.composer.editor.set_text(prompt.clone());
    } else {
        state.composer.history_index = None;
        let draft = std::mem::take(&mut state.composer.draft_before_history);
        state.composer.editor.set_text(draft);
    }
}

fn submit_draft(state: &mut TuiState, metrics: &RenderMetrics) -> UiAction {
    let text = state.composer.editor.take_trimmed();
    state.composer.history_index = None;
    state.composer.slash_selected = 0;
    state.composer.slash_popup_dismissed = None;
    if text.is_empty() {
        open_lowest_visible_research(state, metrics);
        return UiAction::None;
    }
    record_prompt_history(state, &text);
    dispatch_composer_line(state, &text)
}
