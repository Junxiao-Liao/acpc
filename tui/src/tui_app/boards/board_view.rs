use std::collections::BTreeMap;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::board_state::SharedBoard;
use super::board_summary::recipients;
use crate::tui_app::editor_keys::edit_draft;
use crate::tui_app::input::UiAction;
use crate::tui_app::overlay_state::Overlay;
use crate::tui_app::state::{RenderMetrics, TuiState};
use crate::tui_app::ui_chrome::{HitTarget, ScrollZone};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum BoardField {
    To,
    #[default]
    Message,
}

#[derive(Clone)]
pub(crate) struct BoardView {
    pub board: String,
    pub field: BoardField,
    pub scrolled_to: Option<usize>,
}

impl BoardView {
    pub(crate) fn new(board: String) -> Self {
        Self {
            board,
            field: BoardField::default(),
            scrolled_to: None,
        }
    }

    pub(crate) fn scroll_to(&mut self, top: usize, last_top: usize) {
        self.scrolled_to = (top < last_top).then_some(top);
    }

    fn scroll_by_key(&mut self, code: KeyCode, metrics: &RenderMetrics) -> bool {
        let bar = metrics.hit_map.scrollbar_for_zone(ScrollZone::OverlayList);
        let (last, page) = bar.map_or((0, 1), |bar| {
            let page = bar.viewport_items.saturating_sub(1).max(1);
            (bar.max_offset, page)
        });
        let top = self.scrolled_to.map_or(last, |top| top.min(last));
        let top = match code {
            KeyCode::PageUp => top.saturating_sub(page),
            KeyCode::PageDown => top.saturating_add(page),
            KeyCode::Up => top.saturating_sub(1),
            KeyCode::Down => top.saturating_add(1),
            KeyCode::Home => 0,
            KeyCode::End => last,
            _ => return false,
        };
        self.scroll_to(top, last);
        true
    }
}

pub(crate) fn open_board(state: &mut TuiState, name: &str) {
    if state.streaming.boards.contains_key(name) {
        state.overlay.overlay = Some(Overlay::board(name.to_owned()));
    }
}

pub(crate) fn handle_board_view_key(
    state: &mut TuiState,
    view: &mut BoardView,
    key: KeyEvent,
    metrics: &RenderMetrics,
) -> UiAction {
    let Some(board) = state.streaming.boards.get_mut(&view.board) else {
        return UiAction::None;
    };
    let scrolls_by_page = matches!(key.code, KeyCode::PageUp | KeyCode::PageDown);
    if scrolls_by_page || !board.takes_posts {
        view.scroll_by_key(key.code, metrics);
        return UiAction::None;
    }
    match view.field {
        BoardField::To => change_recipient(view, board, key),
        BoardField::Message => return edit_message(view, board, key, metrics),
    }
    UiAction::None
}

fn change_recipient(view: &mut BoardView, board: &mut SharedBoard, key: KeyEvent) {
    match key.code {
        KeyCode::Left => step_recipient(board, -1),
        KeyCode::Right => step_recipient(board, 1),
        KeyCode::Down | KeyCode::Enter => view.field = BoardField::Message,
        KeyCode::Char(_) => {
            view.field = BoardField::Message;
            edit_draft(&mut board.draft.message, key);
        }
        _ => {}
    }
}

fn step_recipient(board: &mut SharedBoard, step: isize) {
    let choices = recipients(board);
    let current = choices.iter().position(|choice| *choice == board.draft.to);
    let next = current
        .unwrap_or(0)
        .saturating_add_signed(step)
        .min(choices.len().saturating_sub(1));
    board.draft.to = choices.into_iter().nth(next).flatten();
}

fn edit_message(
    view: &mut BoardView,
    board: &mut SharedBoard,
    key: KeyEvent,
    metrics: &RenderMetrics,
) -> UiAction {
    let message = &mut board.draft.message;
    let area = HitTarget::BoardField(BoardField::Message);
    let width = metrics.hit_map.area_of(&area).map_or(0, |area| area.width);
    let makes_new_line = key
        .modifiers
        .intersects(KeyModifiers::SHIFT | KeyModifiers::ALT);
    match key.code {
        KeyCode::Up if !message.move_up(width.into()) => view.field = BoardField::To,
        KeyCode::Up => {}
        KeyCode::Down => {
            message.move_down(width.into());
        }
        KeyCode::Home if key.modifiers.is_empty() => message.move_line_start(),
        KeyCode::End if key.modifiers.is_empty() => message.move_line_end(),
        KeyCode::Enter if !makes_new_line => {
            if !message.expanded_text().is_empty() {
                view.scrolled_to = None;
                return UiAction::PostToBoard(view.board.clone());
            }
        }
        _ => {
            edit_draft(message, key);
        }
    }
    UiAction::None
}

pub(crate) fn click_board_field(
    state: &mut TuiState,
    field: BoardField,
    metrics: &RenderMetrics,
    col: u16,
    row: u16,
) {
    let Some(Overlay::Board(view)) = state.overlay.overlay.as_mut() else {
        return;
    };
    let Some(board) = state.streaming.boards.get_mut(&view.board) else {
        return;
    };
    let was_focused = view.field == field;
    view.field = field;
    match field {
        BoardField::To if was_focused => step_recipient_in_circle(board),
        BoardField::To => {}
        BoardField::Message => {
            if let Some(area) = metrics.hit_map.area_of(&HitTarget::BoardField(field)) {
                board.draft.message.move_to_visual_position(
                    area.width.into(),
                    area.height.into(),
                    row.saturating_sub(area.y).into(),
                    col.saturating_sub(area.x).into(),
                );
            }
        }
    }
}

fn step_recipient_in_circle(board: &mut SharedBoard) {
    let is_last = recipients(board).last() == Some(&board.draft.to);
    if is_last {
        board.draft.to = None;
    } else {
        step_recipient(board, 1);
    }
}

pub(crate) fn paste_into_board(
    boards: &mut BTreeMap<String, SharedBoard>,
    view: &mut BoardView,
    text: &str,
) {
    let board = boards.get_mut(&view.board);
    if let Some(board) = board.filter(|board| board.takes_posts) {
        view.field = BoardField::Message;
        board.draft.message.insert_str(text);
    }
}
