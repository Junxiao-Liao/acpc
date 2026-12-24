use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};

use crate::tui_app::markdown_inline::{
    InlineAtom, WrappedAtoms, atom_spans, parse_inline_atoms, wrap_atoms,
};
use crate::tui_app::selection::{RenderedLine, extend_source_map};
use crate::tui_app::theme::{text_color, text_faint_color, text_strong_style};

const GUTTER: &str = "  ";
const GUTTER_WIDTH: usize = 2;
const SEPARATOR: &str = " \u{2502} ";
const SEPARATOR_WIDTH: usize = 3;

pub(crate) fn render_table_rows(rows: &[String], max_width: usize) -> Vec<RenderedLine> {
    let rows: Vec<_> = rows
        .iter()
        .map(|row| split_cells(row))
        .filter(|row| !is_separator(row))
        .collect();
    let cols = rows.iter().map(Vec::len).max().unwrap_or(0);
    if cols == 0 {
        return Vec::new();
    }
    let numeric: Vec<_> = (0..cols).map(|col| is_numeric_column(&rows, col)).collect();
    let styled: Vec<Vec<Vec<InlineAtom<'_>>>> = rows
        .iter()
        .enumerate()
        .map(|(index, row)| {
            (0..cols)
                .map(|col| {
                    parse_inline_atoms(row.get(col).copied().unwrap_or_default(), cell_style(index))
                })
                .collect()
        })
        .collect();
    let overhead = GUTTER_WIDTH + SEPARATOR_WIDTH * (cols - 1);
    let widths = column_widths(&styled, cols, max_width.saturating_sub(overhead));
    let mut out = Vec::new();
    for (index, row) in styled.iter().enumerate() {
        let wrapped: Vec<_> = row
            .iter()
            .zip(&widths)
            .map(|(atoms, &width)| wrap_atoms(atoms, width))
            .collect();
        let height = wrapped.iter().map(Vec::len).max().unwrap_or(0).max(1);
        for sub_row in 0..height {
            out.push(render_cells(&wrapped, &widths, &numeric, index, sub_row));
        }
        if index == 0 && styled.len() > 1 {
            let rule_width = widths.iter().sum::<usize>() + overhead - GUTTER_WIDTH;
            out.push(RenderedLine::plain(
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
            .non_copyable());
        }
    }
    out.push(RenderedLine::empty());
    out
}

fn split_cells(row: &str) -> Vec<&str> {
    let inner = row.strip_prefix('|').unwrap_or(row);
    let inner = inner.strip_suffix('|').unwrap_or(inner);
    inner.split('|').map(str::trim).collect()
}

fn is_separator(row: &[&str]) -> bool {
    row.iter()
        .all(|cell| cell.contains('-') && cell.chars().all(|ch| matches!(ch, '-' | ':' | ' ')))
}

fn is_numeric_column(rows: &[Vec<&str>], column: usize) -> bool {
    let mut cells = rows
        .iter()
        .skip(1)
        .filter_map(|row| row.get(column))
        .filter(|cell| !cell.is_empty())
        .peekable();
    cells.peek().is_some()
        && cells.all(|cell| {
            cell.chars()
                .all(|ch| ch.is_ascii_digit() || matches!(ch, '.' | ',' | '%' | '$' | '-' | '+'))
        })
}

fn cell_style(row: usize) -> Style {
    if row == 0 {
        text_strong_style().add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(text_color())
    }
}

fn faint_style() -> Style {
    Style::default().fg(text_faint_color())
}

fn column_widths(rows: &[Vec<Vec<InlineAtom<'_>>>], cols: usize, available: usize) -> Vec<usize> {
    let mut natural = vec![1; cols];
    let mut minimum = vec![1; cols];
    for row in rows {
        for (col, atoms) in row.iter().enumerate() {
            let width = atoms.iter().map(|atom| atom.width).sum::<usize>();
            natural[col] = natural[col].max(width.min(available));
            minimum[col] = minimum[col].max(atoms.iter().map(|atom| atom.width).max().unwrap_or(0));
        }
    }
    let mut widths: Vec<_> = natural
        .into_iter()
        .zip(&minimum)
        .map(|(width, &floor)| width.max(floor))
        .collect();
    let mut used = widths.iter().sum::<usize>();
    while used > available {
        let Some((col, _)) = widths
            .iter()
            .enumerate()
            .filter(|(col, width)| **width > minimum[*col])
            .max_by_key(|(col, width)| (**width, **width - minimum[*col]))
        else {
            break;
        };
        widths[col] -= 1;
        used -= 1;
    }
    widths
}

fn render_cells(
    row: &[Vec<WrappedAtoms<'_>>],
    widths: &[usize],
    numeric: &[bool],
    row_index: usize,
    sub_row: usize,
) -> RenderedLine {
    let faint = faint_style();
    let mut spans = vec![Span::styled(GUTTER, faint)];
    let mut source = String::new();
    let mut map = vec![(0, 0); GUTTER_WIDTH];
    let join = if row.len() == 1 {
        row[0].get(sub_row).and_then(|(_, join)| *join)
    } else {
        None
    };
    for (col, cell) in row.iter().enumerate() {
        if col > 0 {
            let offset = source.len();
            map.extend(std::iter::repeat_n((offset, offset), SEPARATOR_WIDTH));
            spans.push(Span::styled(SEPARATOR, faint));
            source.push('\t');
        }
        let atoms = cell
            .get(sub_row)
            .map_or(&[][..], |(atoms, _)| atoms.as_slice());
        let used = atoms.iter().map(|atom| atom.width).sum::<usize>();
        let padding = widths[col].saturating_sub(used);
        let right_align = numeric[col] && row_index > 0;
        if right_align {
            push_padding(&mut spans, &mut map, source.len(), padding);
        }
        for span in atom_spans(atoms) {
            extend_source_map(&mut map, &span.content, source.len());
            source.push_str(&span.content);
            spans.push(span);
        }
        if !right_align {
            push_padding(&mut spans, &mut map, source.len(), padding);
        }
    }
    RenderedLine::mapped(Line::from(spans), source, GUTTER_WIDTH, join, map)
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
