use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::tree_nodes::TreeChoice;
use super::tree_rows::TreeFilter;
use super::tree_view::TreeView;
use crate::tui_app::input::UiAction;
use crate::tui_app::overlay_state::Overlay;
use crate::tui_app::state::TuiState;

const PAGE: usize = 10;

pub(crate) fn handle_tree_key(
    view: &mut TreeView,
    key: KeyEvent,
    keep_overlay: &mut bool,
) -> UiAction {
    let selected = view.selected;
    let edits_search = key
        .modifiers
        .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT);
    if view.filter_focused {
        return match key.code {
            KeyCode::Up | KeyCode::Tab | KeyCode::BackTab => UiAction::None,
            KeyCode::Down | KeyCode::Enter => {
                view.filter_focused = false;
                UiAction::None
            }
            KeyCode::Left if !edits_search => {
                view.change_rows(|view| view.filter = view.filter.after(3));
                UiAction::None
            }
            KeyCode::Right if !edits_search => {
                view.change_rows(|view| view.filter = view.filter.after(1));
                UiAction::None
            }
            KeyCode::Home => {
                view.change_rows(|view| view.filter = TreeFilter::ALL[0]);
                UiAction::None
            }
            KeyCode::End => {
                if let Some(last) = TreeFilter::ALL.last().copied() {
                    view.change_rows(|view| view.filter = last);
                }
                UiAction::None
            }
            _ => {
                view.filter_focused = false;
                edit_search(view, key);
                UiAction::None
            }
        };
    }
    let moves_search_cursor = matches!(
        key.code,
        KeyCode::Left | KeyCode::Right | KeyCode::Home | KeyCode::End
    ) && !view.search.is_empty();
    match key.code {
        _ if edits_search || moves_search_cursor => edit_search(view, key),
        KeyCode::Tab | KeyCode::BackTab => {}
        KeyCode::Enter => return choose(view, keep_overlay),
        KeyCode::Up if view.rows.is_empty() || selected == 0 => view.filter_focused = true,
        KeyCode::Up => view.select(selected.saturating_sub(1)),
        KeyCode::Down => view.select(selected + 1),
        KeyCode::PageUp => view.select(selected.saturating_sub(PAGE)),
        KeyCode::PageDown => view.select(selected + PAGE),
        KeyCode::Home => view.select(0),
        KeyCode::End => view.select(usize::MAX),
        KeyCode::Left => view.fold_or_go_up(),
        KeyCode::Right => view.unfold_or_go_down(),
        _ => edit_search(view, key),
    }
    UiAction::None
}

fn edit_search(view: &mut TreeView, key: KeyEvent) {
    let before = view.search.value().to_owned();
    if view.search.handle_key(key) && view.search.value() != before {
        view.change_rows(|_| {});
    }
}

pub(crate) fn click_tree_row(
    view: &mut TreeView,
    row: usize,
    is_double: bool,
    keep_overlay: &mut bool,
) -> UiAction {
    view.filter_focused = false;
    let was_selected = view.selected == row;
    view.select(row);
    if was_selected || is_double {
        choose(view, keep_overlay)
    } else {
        UiAction::None
    }
}

fn choose(view: &TreeView, keep_overlay: &mut bool) -> UiAction {
    match view.selected_node().map(|node| node.choice.clone()) {
        Some(TreeChoice::StayHere) => {
            *keep_overlay = false;
            UiAction::None
        }
        Some(TreeChoice::OpenBranch(session)) => UiAction::ResumeSession(session),
        Some(TreeChoice::EditAgain { point, text }) => UiAction::ContinueFrom {
            point,
            draft: Some(text),
        },
        Some(TreeChoice::ContinueAfter(point)) => UiAction::ContinueFrom { point, draft: None },
        Some(TreeChoice::Unavailable(_)) | None => UiAction::None,
    }
}

pub(crate) fn click_tree_fold(state: &mut TuiState, row: usize) {
    if let Some(Overlay::Tree(view)) = state.overlay.overlay.as_mut() {
        view.filter_focused = false;
        view.select(row);
        view.toggle_fold();
    }
}

pub(crate) fn click_tree_filter(state: &mut TuiState, filter: TreeFilter) {
    if let Some(Overlay::Tree(view)) = state.overlay.overlay.as_mut() {
        view.filter_focused = true;
        view.change_rows(|view| view.filter = filter);
    }
}
