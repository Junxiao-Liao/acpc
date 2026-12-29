use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use rust_i18n::t;
use unicode_width::UnicodeWidthStr;

use super::tree_nodes::{TreeNode, TreeRowKind};
use super::tree_rows::TreeRow;
use crate::strings::overlays;
use crate::time_ago::time_ago;
use crate::tui_app::render::{pad_width, truncate_width};
use crate::tui_app::theme::{
    EMPTY_GUTTER, FOCUS_GUTTER, accent_color, accent_style, code_color, row_focus_bg, text_color,
    text_faint_color, text_muted_color, text_strong_style, tool_color, user_color,
};
use crate::tui_app::worker_display::worker_status_color;

const DEEPEST_INDENT: usize = 6;
const ROLE_WIDTH: usize = 7;
const NARROWEST_SUMMARY: usize = 20;
const LINE_GOES_ON: &str = "│  ";
const NO_LINE: &str = "   ";
const BRANCH: &str = "├─ ";
const LAST_BRANCH: &str = "└─ ";
const FOLDED: &str = "▸ ";
const UNFOLDED: &str = "▾ ";
const SHOWN_BRANCH: &str = "▌ ";

pub(super) struct RowLine {
    pub line: Line<'static>,
    pub fold_mark_column: usize,
}

pub(super) fn row_line(row: &TreeRow, node: &TreeNode, is_selected: bool, width: usize) -> RowLine {
    let mut spans = place_spans(row, is_selected);
    let fold_mark_column = width_of(&spans);
    spans.extend(mark_spans(row, node));
    let used = width_of(&spans);
    let right =
        right_label(row, node).filter(|label| used + NARROWEST_SUMMARY + 2 + label.width() < width);
    let right_width = right.as_ref().map_or(0, |label| label.width() + 3);
    let room = width.saturating_sub(used + right_width);
    let summary = truncate_width(&node.summary, room);
    spans.push(Span::styled(
        pad_width(&summary, room),
        summary_style(node.kind, is_selected),
    ));
    if let Some(label) = right {
        let color = if row.is_here {
            accent_color()
        } else {
            text_faint_color()
        };
        spans.push(Span::styled(
            format!("  {label} "),
            Style::default().fg(color),
        ));
    }
    let line = Line::from(spans);
    RowLine {
        line: if is_selected {
            line.style(Style::default().bg(row_focus_bg()))
        } else {
            line
        },
        fold_mark_column,
    }
}

fn place_spans(row: &TreeRow, is_selected: bool) -> Vec<Span<'static>> {
    let cursor = if is_selected {
        FOCUS_GUTTER
    } else {
        EMPTY_GUTTER
    };
    let own_column = usize::from(row.branch_is_last.is_some());
    let hidden = (row.gutters.len() + own_column).saturating_sub(DEEPEST_INDENT);
    let lines = row
        .gutters
        .iter()
        .skip(hidden)
        .map(|goes_on| if *goes_on { LINE_GOES_ON } else { NO_LINE });
    let branch = row
        .branch_is_last
        .map(|is_last| if is_last { LAST_BRANCH } else { BRANCH });
    std::iter::once(Span::styled(cursor, accent_style()))
        .chain(
            lines
                .chain(branch)
                .map(|line| Span::styled(line, Style::default().fg(text_faint_color()))),
        )
        .collect()
}

fn mark_spans(row: &TreeRow, node: &TreeNode) -> Vec<Span<'static>> {
    let fold_mark = match (row.is_foldable, row.is_folded) {
        (true, true) => FOLDED,
        (true, false) => UNFOLDED,
        (false, _) => EMPTY_GUTTER,
    };
    let branch_mark = if row.is_on_shown_branch {
        SHOWN_BRANCH
    } else {
        EMPTY_GUTTER
    };
    let role = pad_width(&t!(node.kind.role()), ROLE_WIDTH);
    let status = node.state.map(|state| {
        Span::styled(
            format!("{} ", state.glyph()),
            Style::default().fg(worker_status_color(state)),
        )
    });
    [
        Span::styled(fold_mark, Style::default().fg(text_muted_color())),
        Span::styled(branch_mark, accent_style()),
        Span::styled(role, Style::default().fg(role_color(node.kind))),
    ]
    .into_iter()
    .chain(status)
    .collect()
}

fn role_color(kind: TreeRowKind) -> ratatui::style::Color {
    match kind {
        TreeRowKind::User => user_color(),
        TreeRowKind::Answer => accent_color(),
        TreeRowKind::Tool => tool_color(),
        TreeRowKind::Worker => code_color(),
        TreeRowKind::Thought => text_faint_color(),
        TreeRowKind::Decision => text_muted_color(),
    }
}

fn summary_style(kind: TreeRowKind, is_selected: bool) -> Style {
    match kind {
        TreeRowKind::User => text_strong_style(),
        TreeRowKind::Thought => Style::default()
            .fg(text_faint_color())
            .add_modifier(Modifier::ITALIC),
        _ if is_selected => text_strong_style(),
        TreeRowKind::Answer => Style::default().fg(text_color()),
        _ => Style::default().fg(text_muted_color()),
    }
}

fn right_label(row: &TreeRow, node: &TreeNode) -> Option<String> {
    let here = row.is_here.then(|| t!(overlays::TREE_HERE).into_owned());
    let time =
        (row.ends_branch && node.last_activity_ms > 0).then(|| time_ago(node.last_activity_ms));
    let label = here.into_iter().chain(time).collect::<Vec<_>>().join(" · ");
    (!label.is_empty()).then_some(label)
}

fn width_of(spans: &[Span<'_>]) -> usize {
    spans.iter().map(|span| span.content.width()).sum()
}
