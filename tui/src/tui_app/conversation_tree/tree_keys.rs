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
    let filters_back = key.code == KeyCode::BackTab
        || (key.code == KeyCode::Tab && key.modifiers.contains(KeyModifiers::SHIFT));
    let edits_search = key
        .modifiers
        .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT);
    match key.code {
        _ if edits_search => edit_search(view, key),
        _ if filters_back => view.change_rows(|view| view.filter = view.filter.after(3)),
        KeyCode::Tab => view.change_rows(|view| view.filter = view.filter.after(1)),
        KeyCode::Enter => return choose(view, keep_overlay),
        KeyCode::Up => view.select(selected.saturating_sub(1)),
        KeyCode::Down => view.select(selected + 1),
        KeyCode::PageUp => view.select(selected.saturating_sub(PAGE)),
        KeyCode::PageDown => view.select(selected + PAGE),
        KeyCode::Home => view.select(0),
        KeyCode::End => view.select(usize::MAX),
        KeyCode::Left => view.fold_or_go_up(),
        KeyCode::Right => view.unfold_or_go_down(),
        KeyCode::Char('/') if view.search.is_empty() => {}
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
        view.select(row);
        view.toggle_fold();
    }
}

pub(crate) fn click_tree_filter(state: &mut TuiState, filter: TreeFilter) {
    if let Some(Overlay::Tree(view)) = state.overlay.overlay.as_mut() {
        view.change_rows(|view| view.filter = filter);
    }
}
