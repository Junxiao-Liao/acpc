use pulldown_cmark::Alignment;
use ratatui::style::Style;
use ratatui::text::{Line, Span};

use crate::tui_app::markdown_inline::{InlineAtom, WrappedAtoms, atom_spans, wrap_atoms};
use crate::tui_app::selection::{RenderedLine, extend_source_map};
use crate::tui_app::theme::text_faint_color;

const GUTTER: &str = "  ";
const GUTTER_WIDTH: usize = 2;
const SEPARATOR: &str = " \u{2502} ";
const SEPARATOR_WIDTH: usize = 3;

pub(crate) struct MarkdownTable {
    pub alignments: Vec<Alignment>,
    pub rows: Vec<Vec<Vec<InlineAtom>>>,
}

pub(crate) fn render_table(table: &MarkdownTable, max_width: usize) -> Vec<RenderedLine> {
    let cols = table.rows.iter().map(Vec::len).max().unwrap_or(0);
    if cols == 0 {
        return Vec::new();
    }
    let numeric: Vec<_> = (0..cols)
        .map(|col| is_numeric_column(&table.rows, col))
        .collect();
    let overhead = GUTTER_WIDTH + SEPARATOR_WIDTH * (cols - 1);
    let widths = column_widths(&table.rows, cols, max_width.saturating_sub(overhead));
    let mut out = Vec::new();
    for (index, row) in table.rows.iter().enumerate() {
        let wrapped: Vec<_> = row
            .iter()
            .zip(&widths)
            .map(|(atoms, &width)| wrap_atoms(atoms, width))
            .collect();
        let height = wrapped.iter().map(Vec::len).max().unwrap_or(0).max(1);
        for sub_row in 0..height {
            out.push(render_cells(
                &wrapped,
                &widths,
                &table.alignments,
                &numeric,
                index,
                sub_row,
            ));
        }
        if index == 0 && table.rows.len() > 1 {
            out.push(render_header_rule(&widths, overhead, max_width));
        }
    }
    out.push(RenderedLine::empty());
    out
}

fn render_header_rule(widths: &[usize], overhead: usize, max_width: usize) -> RenderedLine {
    let rule_width = widths.iter().sum::<usize>() + overhead - GUTTER_WIDTH;
    RenderedLine::plain(
        Line::from(Span::styled(
            format!(
                "{GUTTER}{}",
                "\u{2500}".repeat(rule_width.min(max_width.saturating_sub(GUTTER_WIDTH)))
            ),
            faint_style(),
        )),
        String::new(),
        GUTTER_WIDTH,
        None,
    )
    .non_copyable()
}

fn is_numeric_column(rows: &[Vec<Vec<InlineAtom>>], column: usize) -> bool {
    let mut cells = rows
        .iter()
        .skip(1)
        .filter_map(|row| row.get(column))
        .map(|atoms| {
            atoms
                .iter()
                .map(|atom| atom.text.as_str())
                .collect::<String>()
        })
        .filter(|cell| !cell.is_empty())
        .peekable();
    cells.peek().is_some()
        && cells.all(|cell| {
            cell.chars()
                .all(|ch| ch.is_ascii_digit() || matches!(ch, '.' | ',' | '%' | '$' | '-' | '+'))
        })
}

fn faint_style() -> Style {
    Style::default().fg(text_faint_color())
}

fn column_widths(rows: &[Vec<Vec<InlineAtom>>], cols: usize, available: usize) -> Vec<usize> {
    let mut natural = vec![1; cols];
    let mut minimum = vec![1; cols];
    for row in rows {
        for ((natural, minimum), atoms) in natural.iter_mut().zip(&mut minimum).zip(row) {
            let width = atoms.iter().map(|atom| atom.width).sum::<usize>();
            *natural = (*natural).max(width.min(available));
            *minimum = (*minimum).max(atoms.iter().map(|atom| atom.width).max().unwrap_or(0));
        }
    }
    let mut widths: Vec<_> = natural
        .into_iter()
        .zip(&minimum)
        .map(|(width, &floor)| width.max(floor))
        .collect();
    let mut used = widths.iter().sum::<usize>();
    while used > available {
        let Some((widest, _)) = widths
            .iter_mut()
            .zip(&minimum)
            .filter(|(width, floor)| **width > **floor)
            .max_by_key(|(width, floor)| (**width, **width - **floor))
        else {
            break;
        };
        *widest -= 1;
        used -= 1;
    }
    widths
}

fn render_cells(
    row: &[Vec<WrappedAtoms>],
    widths: &[usize],
    alignments: &[Alignment],
    numeric: &[bool],
    row_index: usize,
    sub_row: usize,
) -> RenderedLine {
    let faint = faint_style();
    let mut spans = vec![Span::styled(GUTTER, faint)];
    let mut source = String::new();
    let mut map = vec![(0, 0); GUTTER_WIDTH];
    let join = if let [cell] = row {
        cell.get(sub_row).and_then(|(_, join)| *join)
    } else {
        None
    };
    for (col, (cell, width)) in row.iter().zip(widths).enumerate() {
        if col > 0 {
            let offset = source.len();
            map.extend(std::iter::repeat_n((offset, offset), SEPARATOR_WIDTH));
            spans.push(Span::styled(SEPARATOR, faint));
            source.push('\t');
        }
        let atoms = cell
            .get(sub_row)
            .map_or_default(|(atoms, _)| atoms.as_slice());
        let used = atoms.iter().map(|atom| atom.width).sum::<usize>();
        let padding = width.saturating_sub(used);
        let alignment = effective_alignment(alignments, numeric, col, row_index);
        let (before, after) = padding_parts(alignment, padding);
        push_padding(&mut spans, &mut map, source.len(), before);
        for span in atom_spans(atoms) {
            extend_source_map(&mut map, &span.content, source.len());
            source.push_str(&span.content);
            spans.push(span);
        }
        push_padding(&mut spans, &mut map, source.len(), after);
    }
    RenderedLine::mapped(Line::from(spans), source, GUTTER_WIDTH, join, map)
}

fn effective_alignment(
    alignments: &[Alignment],
    numeric: &[bool],
    column: usize,
    row_index: usize,
) -> Alignment {
    if let Some(alignment) = alignments.get(column).copied()
        && alignment != Alignment::None
    {
        return alignment;
    }
    if row_index > 0 && numeric.get(column).copied().unwrap_or(false) {
        Alignment::Right
    } else {
        Alignment::None
    }
}

fn padding_parts(alignment: Alignment, padding: usize) -> (usize, usize) {
    match alignment {
        Alignment::Right => (padding, 0),
        Alignment::Center => (padding / 2, padding - padding / 2),
        Alignment::None | Alignment::Left => (0, padding),
    }
}

fn push_padding(
    spans: &mut Vec<Span<'static>>,
    map: &mut Vec<(usize, usize)>,
    offset: usize,
    padding: usize,
) {
    if padding > 0 {
        map.extend(std::iter::repeat_n((offset, offset), padding));
        spans.push(Span::raw(" ".repeat(padding)));
    }
}
