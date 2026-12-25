use acpc_core::LocalEventStore;
use acpc_core::local_events::lineage::{LineageNode, lineage_family, turn_index};
use crossterm::event::{KeyCode, KeyEvent};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use rust_i18n::t;
use uuid::Uuid;

use crate::strings::overlays;
use crate::tui_app::hit_targets::{HitMap, HitTarget, ScrollZone};
use crate::tui_app::input::UiAction;
use crate::tui_app::markdown::wrap_words;
use crate::tui_app::overlay_state::Overlay;
use crate::tui_app::session_ops::ActiveSession;
use crate::tui_app::state::{ToastKind, TuiState};
use crate::tui_app::theme::{text_color, text_muted_color};
use crate::tui_app::ui_chrome::{full_row, render_dock_chrome, scroll_to_selection};

const PAGE: usize = 8;

#[derive(Clone)]
pub(crate) struct TreeTurn {
    pub end_seq: i64,
    pub preview: String,
    pub branches: usize,
}

#[derive(Clone)]
pub(crate) struct TreeState {
    pub turns: Vec<TreeTurn>,
    pub selected: usize,
    pub scroll: usize,
    pub branches: usize,
    pub confirming: bool,
}

pub(crate) async fn open_tree_overlay(
    active: &Option<ActiveSession>,
    store: &LocalEventStore,
    state: &mut TuiState,
) {
    let Some(live) = active.as_ref() else {
        state.set_toast(
            t!(overlays::TREE_CONNECT_FIRST).into_owned(),
            ToastKind::Info,
        );
        return;
    };
    let source = live.logical_session_id;
    let marks = match turn_index(store, source).await {
        Ok(marks) => marks,
        Err(error) => {
            state.set_toast(
                t!(overlays::TREE_UNAVAILABLE, error = error).into_owned(),
                ToastKind::Error,
            );
            return;
        }
    };
    if marks.is_empty() {
        state.set_toast(t!(overlays::NO_TURNS).into_owned(), ToastKind::Info);
        return;
    }
    let family = lineage_family(store, source).await.unwrap_or_default();
    let turns: Vec<TreeTurn> = marks
        .into_iter()
        .map(|mark| TreeTurn {
            branches: branches_between(&family, source, mark.seq, mark.end_seq),
            end_seq: mark.end_seq,
            preview: mark.preview,
        })
        .collect();
    state.overlay.overlay = Some(Overlay::Tree(Box::new(TreeState {
        selected: turns.len() - 1,
        turns,
        scroll: 0,
        branches: family.len().saturating_sub(1),
        confirming: false,
    })));
}

fn branches_between(family: &[LineageNode], source: Uuid, first: i64, last: i64) -> usize {
    family
        .iter()
        .filter(|node| {
            node.parent_session_id == Some(source)
                && node
                    .fork_seq
                    .is_some_and(|seq| (first..=last).contains(&seq))
        })
        .count()
}

pub(crate) fn handle_tree_key(
    tree: &mut TreeState,
    key: KeyEvent,
    keep_overlay: &mut bool,
) -> UiAction {
    if key.code == KeyCode::Enter {
        return choose_turn(tree, keep_overlay);
    }
    if tree.confirming {
        return UiAction::None;
    }
    let last = tree.turns.len().saturating_sub(1);
    tree.selected = match key.code {
        KeyCode::Up => tree.selected.saturating_sub(1),
        KeyCode::Down => (tree.selected + 1).min(last),
        KeyCode::PageUp => tree.selected.saturating_sub(PAGE),
        KeyCode::PageDown => (tree.selected + PAGE).min(last),
        KeyCode::Home => 0,
        KeyCode::End => last,
        _ => tree.selected,
    };
    tree.scroll = tree.scroll.min(tree.selected);
    UiAction::None
}

pub(crate) fn choose_turn(tree: &mut TreeState, keep_overlay: &mut bool) -> UiAction {
    if !tree.confirming {
        tree.confirming = true;
        return UiAction::None;
    }
    let Some(turn) = tree.turns.get(tree.selected) else {
        return UiAction::None;
    };
    *keep_overlay = false;
    UiAction::ForkSession {
        up_to_seq: Some(turn.end_seq),
    }
}

pub(crate) fn render_tree_overlay(
    frame: &mut Frame<'_>,
    area: Rect,
    tree: &TreeState,
    hit_map: &mut HitMap,
) {
    if tree.confirming {
        render_question(frame, area, tree, hit_map);
        return;
    }
    let title = match tree.branches {
        0 => t!(overlays::TREE_TITLE).into_owned(),
        count => t!(
            overlays::TREE_TITLE_BRANCHES,
            branches = branch_count(count)
        )
        .into_owned(),
    };
    let desired = tree.turns.len().clamp(3, 14) as u16 + 2;
    let hint = t!(overlays::TREE_HINT);
    let inner = render_dock_chrome(frame, area, desired, &title, hint.as_ref(), hit_map);
    hit_map.push_scroll_zone(inner, ScrollZone::OverlayList);
    let visible = inner.height as usize;
    let start = scroll_to_selection(tree.scroll, tree.selected, tree.turns.len(), visible);
    let number_width = tree.turns.len().to_string().len();
    let lines: Vec<Line<'static>> = tree
        .turns
        .iter()
        .enumerate()
        .skip(start)
        .take(visible)
        .map(|(index, turn)| {
            let branches = match turn.branches {
                0 => String::new(),
                count => branch_count(count),
            };
            full_row(
                index == tree.selected,
                inner.width as usize,
                &format!("{:>number_width$}  {}", index + 1, turn.preview),
                &branches,
                text_color(),
                text_muted_color(),
            )
        })
        .collect();
    for offset in 0..lines.len() {
        hit_map.push_target(
            Rect::new(inner.x, inner.y + offset as u16, inner.width, 1),
            HitTarget::PickerRow(start + offset),
        );
    }
    frame.render_widget(Paragraph::new(lines), inner);
}

fn render_question(frame: &mut Frame<'_>, area: Rect, tree: &TreeState, hit_map: &mut HitMap) {
    let question = t!(overlays::TREE_CONFIRM, turn = tree.selected + 1);
    let lines: Vec<Line<'static>> =
        wrap_words(&question, area.width.saturating_sub(4).max(1) as usize)
            .into_iter()
            .map(|line| Line::from(Span::raw(format!("  {}", line.text))))
            .collect();
    let inner = render_dock_chrome(
        frame,
        area,
        lines.len() as u16 + 2,
        t!(overlays::TREE_TITLE).as_ref(),
        t!(overlays::TREE_CONFIRM_HINT).as_ref(),
        hit_map,
    );
    frame.render_widget(Paragraph::new(lines), inner);
}

fn branch_count(count: usize) -> String {
    match count {
        1 => t!(overlays::ONE_BRANCH),
        count => t!(overlays::BRANCHES, count = count),
    }
    .into_owned()
}
