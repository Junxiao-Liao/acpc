use pulldown_cmark::Alignment;
use ratatui::style::Style;
use ratatui::text::{Line, Span};

use crate::tui_app::markdown_inline::{InlineAtom, WrappedAtoms, atom_spans, wrap_atoms};
use crate::tui_app::selection::{RenderedLine, extend_source_map};
use crate::tui_app::theme::border_color;

const GUTTER: &str = "  ";
const GUTTER_WIDTH: usize = 2;

pub(crate) struct MarkdownTable {
    pub alignments: Vec<Alignment>,
    pub rows: Vec<Vec<Vec<InlineAtom>>>,
}

struct TableFrame {
    pad: usize,
    left: &'static str,
    middle: &'static str,
    right: &'static str,
    left_width: usize,
    middle_width: usize,
    right_width: usize,
}

impl TableFrame {
    fn for_width(cols: usize, max_width: usize) -> Self {
        let standard_overhead = GUTTER_WIDTH + cols * 3 + 1;
        if max_width < standard_overhead + cols {
            Self {
                pad: 0,
                left: "│",
                middle: "│",
                right: "│",
                left_width: 1,
                middle_width: 1,
                right_width: 1,
            }
        } else {
            Self {
                pad: 2,
                left: "│ ",
                middle: " │ ",
                right: " │",
                left_width: 2,
                middle_width: 3,
                right_width: 2,
            }
        }
    }

    fn overhead(&self, cols: usize) -> usize {
        GUTTER_WIDTH + self.left_width + self.middle_width * (cols - 1) + self.right_width
    }

    fn border_line(&self, widths: &[usize], left: &str, middle: &str, right: &str) -> RenderedLine {
        let mut line = String::from(GUTTER);
        for (col, width) in widths.iter().enumerate() {
            line.push_str(if col == 0 { left } else { middle });
            line.push_str(&"─".repeat(*width + self.pad));
        }
        line.push_str(right);
        RenderedLine::plain(
            Line::from(Span::styled(line, border_style())),
            String::new(),
            GUTTER_WIDTH,
            None,
        )
        .non_copyable()
    }
}

struct TableLayout<'a> {
    widths: &'a [usize],
    alignments: &'a [Alignment],
    numeric: &'a [bool],
    frame: &'a TableFrame,
}

pub(crate) fn render_table(table: &MarkdownTable, max_width: usize) -> Vec<RenderedLine> {
    let cols = table.rows.iter().map(Vec::len).max().unwrap_or(0);
    if cols == 0 {
        return Vec::new();
    }
    let numeric: Vec<_> = (0..cols)
        .map(|col| is_numeric_column(&table.rows, col))
        .collect();
    let frame = TableFrame::for_width(cols, max_width);
    let widths = column_widths(
        &table.rows,
        cols,
        max_width.saturating_sub(frame.overhead(cols)).max(cols),
    );
    let layout = TableLayout {
        widths: &widths,
        alignments: &table.alignments,
        numeric: &numeric,
        frame: &frame,
    };
    let wrapped_rows: Vec<Vec<Vec<WrappedAtoms>>> = table
        .rows
        .iter()
        .map(|row| {
            row.iter()
                .zip(&widths)
                .map(|(atoms, &width)| wrap_atoms(atoms, width))
                .collect()
        })
        .collect();
    let body_wraps = wrapped_rows
        .iter()
        .skip(1)
        .any(|row| row.iter().any(|cell| cell.len() > 1));
    let mut out = vec![frame.border_line(&widths, "╭", "┬", "╮")];
    for (index, wrapped) in wrapped_rows.iter().enumerate() {
        if index > 1 && body_wraps {
            out.push(frame.border_line(&widths, "├", "┼", "┤"));
        }
        let height = wrapped.iter().map(Vec::len).max().unwrap_or(0).max(1);
        for sub_row in 0..height {
            out.push(render_cells(wrapped, &layout, index, sub_row));
        }
        if index == 0 && wrapped_rows.len() > 1 {
            out.push(frame.border_line(&widths, "├", "┼", "┤"));
        }
    }
    out.push(frame.border_line(&widths, "╰", "┴", "╯"));
    out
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

fn border_style() -> Style {
    Style::default().fg(border_color())
}

fn column_widths(rows: &[Vec<Vec<InlineAtom>>], cols: usize, available: usize) -> Vec<usize> {
    let mut natural = vec![1; cols];
    let mut longest_word = vec![1; cols];
    let mut widest_character = vec![1; cols];
    for row in rows {
        for (column, atoms) in row.iter().enumerate() {
            let words = atoms.split(|atom| atom.text == " ").map(atoms_width);
            let characters = atoms.iter().map(|atom| atom.width);
            raise(&mut natural, column, atoms_width(atoms).min(available));
            raise(&mut longest_word, column, words.max().unwrap_or(0));
            raise(&mut widest_character, column, characters.max().unwrap_or(0));
        }
    }
    raise_all(&mut natural, &widest_character);
    let without_broken_words = shrink_to_fit(natural, &longest_word, available);
    shrink_to_fit(without_broken_words, &widest_character, available)
}

fn atoms_width(atoms: &[InlineAtom]) -> usize {
    atoms.iter().map(|atom| atom.width).sum()
}

fn raise(widths: &mut [usize], column: usize, width: usize) {
    if let Some(known) = widths.get_mut(column) {
        *known = width.max(*known);
    }
}

fn raise_all(widths: &mut [usize], floors: &[usize]) {
    for (width, floor) in widths.iter_mut().zip(floors) {
        *width = (*width).max(*floor);
    }
}

fn shrink_to_fit(mut widths: Vec<usize>, floors: &[usize], available: usize) -> Vec<usize> {
    let mut used = widths.iter().sum::<usize>();
    while used > available {
        let Some((widest, _)) = widths
            .iter_mut()
            .zip(floors)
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
    layout: &TableLayout<'_>,
    row_index: usize,
    sub_row: usize,
) -> RenderedLine {
    let TableLayout {
        widths,
        alignments,
        numeric,
        frame,
    } = *layout;
    let border = border_style();
    let mut spans = vec![
        Span::styled(GUTTER, border),
        Span::styled(frame.left, border),
    ];
    let mut source = String::new();
    let mut map = vec![(0, 0); GUTTER_WIDTH + frame.left_width];
    let join = if let [cell] = row {
        cell.get(sub_row).and_then(|(_, join)| *join)
    } else {
        None
    };
    for (col, (cell, width)) in row.iter().zip(widths).enumerate() {
        if col > 0 {
            let offset = source.len();
            map.extend(std::iter::repeat_n((offset, offset), frame.middle_width));
            spans.push(Span::styled(frame.middle, border));
            source.push('\t');
        }
        let atoms = cell
            .get(sub_row)
            .map_or_default(|(atoms, _)| atoms.as_slice());
        let used = atoms_width(atoms);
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
    let end = source.len();
    map.extend(std::iter::repeat_n((end, end), frame.right_width));
    spans.push(Span::styled(frame.right, border));
    RenderedLine::mapped(
        Line::from(spans),
        source,
        GUTTER_WIDTH + frame.left_width,
        join,
        map,
    )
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
