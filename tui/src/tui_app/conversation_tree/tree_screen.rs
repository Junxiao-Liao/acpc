use std::borrow::Cow;

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use rust_i18n::t;
use unicode_width::UnicodeWidthStr;

use super::tree_nodes::{TreeChoice, TreeNode};
use super::tree_row_line::row_line;
use super::tree_rows::TreeFilter;
use super::tree_view::TreeView;
use crate::strings::{app, overlays};
use crate::tui_app::markdown::wrap_words;
use crate::tui_app::render::{render_hairline, spinner_frame};
use crate::tui_app::render_docks_misc::render_search_input_with_cursor;
use crate::tui_app::state::TuiState;
use crate::tui_app::theme::{
    accent_color, accent_style, border_color, filled_style, row_focus_bg, text_color,
    text_muted_color, text_muted_style, warn_color,
};
use crate::tui_app::ui_chrome::{
    HitMap, HitTarget, ScrollZone, render_screen_chrome, render_scrollbar, scroll_to_selection,
};

const LEAST_HEIGHT_WITH_PREVIEW: u16 = 12;
const TALLEST_PREVIEW: u16 = 8;
const FOLD_MARK_WIDTH: u16 = 2;

type Hint = (&'static str, Cow<'static, str>, Option<HitTarget>);

pub(crate) fn render_tree_screen(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &TuiState,
    view: &TreeView,
    hit_map: &mut HitMap,
) {
    let title = t!(overlays::TREE_TITLE);
    let body = render_screen_chrome(
        frame,
        area,
        &["acpc", title.as_ref()],
        filter_spans(view.filter, view.filter_focused),
        &key_hints(view),
        hit_map,
    );
    push_filter_targets(area, hit_map);
    let [search, rest] = Layout::vertical([Constraint::Length(1), Constraint::Fill(1)]).areas(body);
    render_search_input_with_cursor(
        frame,
        search,
        &view.search,
        &t!(overlays::TREE_SEARCH_PLACEHOLDER),
        !view.filter_focused,
        hit_map,
    );
    if view.is_loading {
        let place = Rect::new(search.right().saturating_sub(3), search.y, 2, 1);
        frame.render_widget(Span::styled(spinner_frame(state), accent_style()), place);
    }
    let preview_height = if view.rows.is_empty() || rest.height < LEAST_HEIGHT_WITH_PREVIEW {
        0
    } else {
        (rest.height / 3).min(TALLEST_PREVIEW)
    };
    let [list, preview] =
        Layout::vertical([Constraint::Fill(1), Constraint::Length(preview_height)]).areas(rest);
    render_rows(frame, list, state, view, hit_map);
    if let Some(node) = view.selected_node().filter(|_| preview_height > 1) {
        render_preview(frame, preview, node);
    }
}

fn filter_labels() -> impl Iterator<Item = (TreeFilter, String)> {
    TreeFilter::ALL
        .into_iter()
        .map(|filter| (filter, format!(" {} ", t!(filter.label()))))
}

fn filter_spans(shown: TreeFilter, focused: bool) -> Vec<Span<'static>> {
    let prefix = if focused {
        Some(Span::styled(
            "▸ ",
            accent_style().add_modifier(Modifier::BOLD),
        ))
    } else {
        None
    };
    prefix
        .into_iter()
        .chain(filter_labels().map(|(filter, label)| {
            let style = if filter == shown {
                filled_style(accent_color()).add_modifier(Modifier::BOLD)
            } else if focused {
                Style::default().fg(text_color()).bg(row_focus_bg())
            } else {
                text_muted_style()
            };
            Span::styled(label, style)
        }))
        .collect()
}

fn push_filter_targets(area: Rect, hit_map: &mut HitMap) {
    let total: u16 = filter_labels().map(|(_, label)| label.width() as u16).sum();
    let mut x = area.right().saturating_sub(1 + total);
    for (filter, label) in filter_labels() {
        let width = label.width() as u16;
        hit_map.push_target(
            Rect::new(x, area.y, width, 1),
            HitTarget::TreeFilter(filter),
        );
        x += width;
    }
}

fn key_hints(view: &TreeView) -> Vec<Hint> {
    if view.filter_focused {
        return vec![
            ("←→", t!(overlays::TREE_HINT_FILTER), None),
            ("↓", t!(overlays::TREE_HINT_TREE), None),
            ("Esc", t!(app::HINT_BACK), Some(HitTarget::CloseOverlay)),
        ];
    }
    let esc = if view.search.is_empty() {
        t!(app::HINT_CLOSE)
    } else {
        t!(app::HINT_CLEAR_SEARCH)
    };
    let left_right = if view.search.is_empty() {
        ("←→", t!(overlays::TREE_HINT_FOLD), None)
    } else {
        ("←→", t!(overlays::TREE_HINT_CURSOR), None)
    };
    let enter = view.selected_node().and_then(|node| match node.choice {
        TreeChoice::StayHere => Some(overlays::TREE_ENTER_STAY),
        TreeChoice::OpenBranch(_) => Some(overlays::TREE_ENTER_OPEN),
        TreeChoice::EditAgain { .. } => Some(overlays::TREE_ENTER_EDIT),
        TreeChoice::ContinueAfter(_) => Some(overlays::TREE_ENTER_CONTINUE),
        TreeChoice::Unavailable(_) => None,
    });
    let enter_key = HitTarget::PressKey(crossterm::event::KeyCode::Enter);
    let top_filter = (view.rows.is_empty() || view.selected == 0)
        .then(|| ("↑", t!(overlays::TREE_HINT_FILTER), None));
    [("↑↓", t!(app::HINT_MOVE), None), left_right]
        .into_iter()
        .chain(top_filter)
        .chain(enter.map(|label| ("Enter", t!(label), Some(enter_key))))
        .chain([("Esc", esc, Some(HitTarget::CloseOverlay))])
        .collect()
}

fn render_rows(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &TuiState,
    view: &TreeView,
    hit_map: &mut HitMap,
) {
    hit_map.push_scroll_zone(area, ScrollZone::OverlayList);
    if view.rows.is_empty() {
        if !view.is_loading {
            let nothing = format!("  {}", t!(overlays::TREE_NOTHING_MATCHES));
            frame.render_widget(Span::styled(nothing, text_muted_style()), area);
        }
        return;
    }
    let height = usize::from(area.height);
    let total = view.rows.len();
    let scroll = if view.follows_selection {
        scroll_to_selection(view.scroll, view.selected, total, height)
    } else {
        view.scroll.min(total.saturating_sub(height))
    };
    let width = area.width.saturating_sub(1);
    let shown = view.rows.iter().enumerate().skip(scroll);
    for (y, (index, row)) in (area.y..area.bottom()).zip(shown) {
        let Some(node) = view.nodes.get(row.node) else {
            continue;
        };
        let place = Rect::new(area.x, y, width, 1);
        let drawn = row_line(row, node, index == view.selected, usize::from(width));
        frame.render_widget(drawn.line, place);
        hit_map.push_target(place, HitTarget::PickerRow(index));
        if row.is_foldable {
            let mark = Rect::new(
                area.x + drawn.fold_mark_column as u16,
                y,
                FOLD_MARK_WIDTH,
                1,
            );
            hit_map.push_target(mark, HitTarget::TreeFold(index));
        }
    }
    let dragging = state.viewport.active_scrollbar_drag == Some(ScrollZone::OverlayList);
    if let Some(bar) = render_scrollbar(frame, area, total, height, scroll, dragging) {
        hit_map.push_scrollbar(ScrollZone::OverlayList, bar);
    }
}

fn render_preview(frame: &mut Frame<'_>, area: Rect, node: &TreeNode) {
    let [rule, text] = Layout::vertical([Constraint::Length(1), Constraint::Fill(1)]).areas(area);
    render_hairline(frame, rule, border_color());
    let width = usize::from(text.width.saturating_sub(4)).max(12);
    let reason = match node.choice {
        TreeChoice::Unavailable(reason) => Some(t!(reason).into_owned()),
        _ => None,
    };
    let reason = reason.iter().map(|reason| (reason.as_str(), warn_color()));
    let said = node
        .preview
        .lines()
        .filter(|line| !line.trim().is_empty())
        .enumerate()
        .map(|(index, line)| {
            let is_heading = index == 0 || !node.kind.has_heading();
            (line, preview_color(is_heading))
        });
    let lines: Vec<Line<'static>> = reason
        .chain(said)
        .flat_map(|(line, color)| {
            wrap_words(line, width)
                .into_iter()
                .map(move |row| Line::styled(format!("  {}", row.text), Style::default().fg(color)))
        })
        .take(usize::from(text.height))
        .collect();
    frame.render_widget(Paragraph::new(lines), text);
}

fn preview_color(is_heading: bool) -> Color {
    if is_heading {
        text_color()
    } else {
        text_muted_color()
    }
}
