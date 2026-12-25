use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use unicode_width::UnicodeWidthStr;

use crate::tui_app::markdown::{wrap_name, wrap_words};
use crate::tui_app::selection::RenderedLine;
use crate::tui_app::text_sanitize::sanitize_single_line;
use crate::tui_app::theme::text_muted_style;

pub(super) const EMPTY_MARK: &str = "  ";
const SEPARATOR: &str = " · ";

pub(super) fn marked_lines(
    mark: &str,
    color: Color,
    text: &str,
    style: Style,
    width: usize,
) -> Vec<RenderedLine> {
    let text = sanitize_single_line(text);
    if text.is_empty() {
        return Vec::new();
    }
    wrap_words(&text, width.saturating_sub(mark.width()).max(8))
        .into_iter()
        .enumerate()
        .map(|(row, words)| {
            let start = mark_of_row(mark, color, row);
            RenderedLine::from_styled_spans(
                mark.width(),
                vec![start, Span::styled(words.text, style)],
                words.join_with_previous,
            )
        })
        .collect()
}

pub(super) fn text_lines(text: &str, style: Style, width: usize) -> Vec<RenderedLine> {
    marked_lines(EMPTY_MARK, Color::Reset, text, style, width)
}

pub(super) fn address_lines(
    start: &str,
    address: &str,
    style: Style,
    width: usize,
) -> Vec<Line<'static>> {
    let room = width.saturating_sub(start.width()).max(8);
    wrap_name(&sanitize_single_line(address), room)
        .into_iter()
        .enumerate()
        .map(|(row, text)| {
            let start = if row == 0 {
                start.to_owned()
            } else {
                " ".repeat(start.width())
            };
            Line::from(vec![
                Span::styled(start, text_muted_style()),
                Span::styled(text, style),
            ])
        })
        .collect()
}

pub(super) fn fact_lines(
    mark: &str,
    color: Color,
    facts: impl IntoIterator<Item = (String, Style)>,
    width: usize,
) -> Vec<RenderedLine> {
    let used = |row: &Vec<Span<'static>>| row.iter().map(Span::width).sum::<usize>();
    let mut rows: Vec<Vec<Span<'static>>> = Vec::new();
    for (text, style) in facts {
        let fact = Span::styled(text, style);
        match rows.last_mut() {
            Some(row) if used(row) + SEPARATOR.width() + fact.width() <= width => {
                row.extend([Span::styled(SEPARATOR, text_muted_style()), fact]);
            }
            _ => rows.push(vec![mark_of_row(mark, color, rows.len()), fact]),
        }
    }
    rows.into_iter()
        .map(|row| RenderedLine::from_styled_spans(mark.width(), row, None))
        .collect()
}

pub(super) fn plain_lines(lines: Vec<RenderedLine>) -> Vec<Line<'static>> {
    lines
        .into_iter()
        .map(|mut line| {
            if line.copy_block.is_some() {
                line.line.spans.pop();
            }
            line.line
        })
        .collect()
}

fn mark_of_row(mark: &str, color: Color, row: usize) -> Span<'static> {
    let text = if row == 0 {
        mark.to_owned()
    } else {
        " ".repeat(mark.width())
    };
    Span::styled(
        text,
        Style::default().fg(color).add_modifier(Modifier::BOLD),
    )
}
