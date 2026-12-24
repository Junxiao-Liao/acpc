use acpc_core::LocalEventStore;
use acpc_core::local_events::lineage::{lineage_family, turn_index};
use crossterm::event::{KeyCode, KeyEvent};
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, Paragraph};

use rust_i18n::t;

use crate::strings::overlays;
use crate::tui_app::hit_targets::{HitMap, HitTarget};
use crate::tui_app::input::UiAction;
use crate::tui_app::overlay_state::Overlay;
use crate::tui_app::session_ops::ActiveSession;
use crate::tui_app::state::{ToastKind, TuiState};
use crate::tui_app::theme::{
    accent_style, surface_bg, text_faint_color, text_muted_style, text_strong_style,
};

#[derive(Clone)]
pub(crate) struct TreeRow {
    pub seq: i64,
    pub preview: String,
    pub branch_labels: Vec<String>,
}

#[derive(Clone)]
pub(crate) struct TreeState {
    pub rows: Vec<TreeRow>,
    pub selected: usize,
    pub scroll: usize,
    pub branch_count: usize,
    pub head_seq: i64,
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
    let turns = match turn_index(store, source).await {
        Ok(turns) => turns,
        Err(error) => {
            state.set_toast(
                t!(overlays::TREE_UNAVAILABLE, error = error).into_owned(),
                ToastKind::Error,
            );
            return;
        }
    };
    let family = lineage_family(store, source).await.unwrap_or_default();
    let head = store.head(source).await.unwrap_or(1);
    let mut rows: Vec<TreeRow> = turns
        .into_iter()
        .map(|mark| {
            let branch_labels = family
                .iter()
                .filter(|node| {
                    node.parent_session_id == Some(source) && node.fork_seq == Some(mark.seq)
                })
                .map(|node| {
                    t!(
                        overlays::BRANCH_LABEL,
                        id = &node.logical_session_id.to_string()[..8]
                    )
                    .into_owned()
                })
                .collect();
            TreeRow {
                seq: mark.seq,
                preview: mark.preview,
                branch_labels,
            }
        })
        .collect();
    if rows.is_empty() {
        rows.push(TreeRow {
            seq: 1,
            preview: t!(overlays::SESSION_START).into_owned(),
            branch_labels: Vec::new(),
        });
    }
    let branch_count = family.len().saturating_sub(1);
    let selected = rows.len().saturating_sub(1);
    state.overlay.overlay = Some(Overlay::Tree(Box::new(TreeState {
        rows,
        selected,
        scroll: 0,
        branch_count,
        head_seq: head,
    })));
}

pub(crate) fn handle_tree_key(
    tree: &mut TreeState,
    key: KeyEvent,
    keep_overlay: &mut bool,
) -> UiAction {
    match key.code {
        KeyCode::Up => {
            tree.selected = tree.selected.saturating_sub(1);
            if tree.selected < tree.scroll {
                tree.scroll = tree.selected;
            }
            UiAction::None
        }
        KeyCode::Down => {
            if tree.selected + 1 < tree.rows.len() {
                tree.selected += 1;
            }
            UiAction::None
        }
        KeyCode::PageUp => {
            tree.selected = tree.selected.saturating_sub(8);
            tree.scroll = tree.scroll.min(tree.selected);
            UiAction::None
        }
        KeyCode::PageDown => {
            tree.selected = (tree.selected + 8).min(tree.rows.len().saturating_sub(1));
            UiAction::None
        }
        KeyCode::Home => {
            tree.selected = 0;
            tree.scroll = 0;
            UiAction::None
        }
        KeyCode::End => {
            tree.selected = tree.rows.len().saturating_sub(1);
            UiAction::None
        }
        KeyCode::Enter => {
            let Some(row) = tree.rows.get(tree.selected) else {
                return UiAction::None;
            };
            *keep_overlay = false;
            UiAction::ForkSession {
                up_to_seq: Some(row.seq),
            }
        }
        KeyCode::Char('f') | KeyCode::Char('F') => {
            let Some(row) = tree.rows.get(tree.selected) else {
                return UiAction::None;
            };
            *keep_overlay = false;
            UiAction::ForkSession {
                up_to_seq: Some(row.seq),
            }
        }
        _ => UiAction::None,
    }
}

pub(crate) fn render_tree_overlay(
    frame: &mut Frame<'_>,
    area: Rect,
    tree: &TreeState,
    hit_map: &mut HitMap,
) {
    let width = area.width.clamp(30, 76);
    let height = area.height.clamp(8, 22);
    let x = area.x + (area.width.saturating_sub(width)) / 2;
    let y = area.y + (area.height.saturating_sub(height)) / 2;
    let popup = Rect::new(x, y, width, height);
    frame.render_widget(Clear, popup);
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(text_faint_color()))
        .style(Style::default().bg(surface_bg()))
        .title(t!(overlays::TREE_TITLE));
    let inner = block.inner(popup);
    frame.render_widget(block, popup);
    let [subtitle_area, list_area, footer_area] = Layout::vertical([
        Constraint::Length(2),
        Constraint::Min(3),
        Constraint::Length(1),
    ])
    .areas(inner);
    let subtitle = if tree.branch_count == 0 {
        t!(overlays::TREE_SUBTITLE_NONE).into_owned()
    } else {
        t!(overlays::TREE_SUBTITLE_BRANCHES, count = tree.branch_count).into_owned()
    };
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(subtitle, text_muted_style()))),
        subtitle_area,
    );
    let view_height = list_area.height as usize;
    let scroll = tree.scroll.min(tree.rows.len().saturating_sub(1));
    let mut lines: Vec<Line<'static>> = Vec::new();
    for (idx, row) in tree.rows.iter().enumerate().skip(scroll).take(view_height) {
        let focused = idx == tree.selected;
        let marker = if focused { "›" } else { " " };
        let branches = if row.branch_labels.is_empty() {
            String::new()
        } else {
            format!("  ⑂ {}", row.branch_labels.join(", "))
        };
        let leaf = if row.seq == tree.head_seq { " ●" } else { "" };
        let text = t!(
            overlays::TREE_TURN_ROW,
            marker = marker,
            seq = format!("{:>3}", row.seq),
            preview = row.preview,
            branches = branches,
            leaf = leaf
        )
        .into_owned();
        let style = if focused {
            accent_style().add_modifier(Modifier::BOLD)
        } else if row.seq == tree.head_seq {
            text_strong_style()
        } else {
            text_muted_style()
        };
        lines.push(Line::from(Span::styled(text, style)));
    }
    if tree.rows.is_empty() {
        lines.push(Line::from(Span::styled(
            t!(overlays::NO_TURNS),
            text_muted_style(),
        )));
    }
    frame.render_widget(Paragraph::new(lines), list_area);
    for offset in 0..view_height {
        let idx = scroll + offset;
        if idx < tree.rows.len() {
            hit_map.push_target(
                Rect::new(list_area.x, list_area.y + offset as u16, list_area.width, 1),
                HitTarget::TreeRow(idx),
            );
        }
    }
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            t!(overlays::TREE_FOOTER).as_ref(),
            Style::default().fg(text_faint_color()),
        ))),
        footer_area,
    );
}
