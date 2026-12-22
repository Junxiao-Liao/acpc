use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};

use crate::tui_app::selection::{RenderedLine, cell_width, text_width};
use crate::tui_app::theme::{text_color, text_faint_color, text_strong_style};

pub(crate) fn render_table_rows(rows: &[String], max_width: usize) -> Vec<RenderedLine> {
    let parsed: Vec<Vec<String>> = rows
        .iter()
        .map(|row| {
            row.trim_matches('|')
                .split('|')
                .map(|cell| cell.trim().to_owned())
                .collect()
        })
        .collect();
    let data: Vec<&Vec<String>> = parsed
        .iter()
        .filter(|row| {
            !row.iter().all(|cell| {
                !cell.is_empty() && cell.chars().all(|ch| matches!(ch, '-' | ':' | ' '))
            })
        })
        .collect();
    if data.is_empty() {
        return Vec::new();
    }
    let cols = data.iter().map(|row| row.len()).max().unwrap_or(0);
    if cols == 0 {
        return Vec::new();
    }
    let normalized: Vec<Vec<String>> = data
        .iter()
        .map(|row| {
            let mut row = (*row).clone();
            row.resize(cols, String::new());
            row
        })
        .collect();
    let mut widths = vec![0usize; cols];
    for row in &normalized {
        for (col, cell) in row.iter().enumerate() {
            widths[col] = widths[col].max(text_width(cell)).min(32);
        }
    }
    let available = max_width
        .saturating_sub(4 + 3 * cols.saturating_sub(1))
        .max(cols);
    while widths.iter().sum::<usize>() > available {
        let Some((idx, widest)) = widths
            .iter()
            .copied()
            .enumerate()
            .max_by_key(|(_, width)| *width)
        else {
            break;
        };
        if widest <= 1 {
            break;
        }
        widths[idx] = widest - 1;
    }
    let numeric: Vec<bool> = (0..cols)
        .map(|col| {
            let cells = normalized
                .iter()
                .skip(1)
                .map(|row| row[col].trim())
                .filter(|cell| !cell.is_empty());
            let count = cells.clone().count();
            count > 0
                && cells.filter(|cell| !cell.is_empty()).all(|cell| {
                    cell.chars().all(|ch| {
                        ch.is_ascii_digit() || matches!(ch, '.' | ',' | '%' | '$' | '-' | '+')
                    })
                })
        })
        .collect();
    let mut out = Vec::new();
    for (row_idx, row) in normalized.iter().enumerate() {
        let faint = Style::default().fg(text_faint_color());
        let mut spans = vec![Span::styled("  ", faint)];
        let mut source = String::new();
        let mut col_map = vec![(0usize, 0usize); 2];
        for (col, cell) in row.iter().enumerate() {
            if col > 0 {
                let tab_byte = source.len();
                for _ in 0..text_width(" │ ") {
                    col_map.push((tab_byte, tab_byte));
                }
                spans.push(Span::styled(" │ ", faint));
                source.push('\t');
            }
            let fitted = fit_table_cell(cell, widths[col], numeric[col] && row_idx > 0);
            let content_base = source.len();
            for _ in 0..fitted.leading_pad {
                col_map.push((content_base, content_base));
            }
            let mut content_end = content_base;
            for (byte_rel, ch) in fitted.content.char_indices() {
                let byte = content_base + byte_rel;
                let byte_end = byte + ch.len_utf8();
                let width = cell_width(ch);
                if width == 0 {
                    if let Some(last) = col_map.last_mut()
                        && last.1 > last.0
                    {
                        last.1 = byte_end;
                    }
                    continue;
                }
                for _ in 0..width {
                    col_map.push((byte, byte_end));
                }
                content_end = byte_end;
            }
            source.push_str(&fitted.content);
            for _ in 0..fitted.trailing_pad {
                col_map.push((content_end, content_end));
            }
            let style = if row_idx == 0 {
                text_strong_style().add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(text_color())
            };
            spans.push(Span::styled(fitted.display, style));
        }
        out.push(RenderedLine::mapped(
            Line::from(spans),
            source,
            2,
            None,
            col_map,
        ));
        if row_idx == 0 && normalized.len() > 1 {
            let rule_width = widths.iter().sum::<usize>() + 3 * cols.saturating_sub(1);
            out.push(RenderedLine::plain(
                Line::from(Span::styled(
                    format!(
                        "  {}",
                        "─".repeat(rule_width.min(max_width.saturating_sub(2)))
                    ),
                    Style::default().fg(text_faint_color()),
                )),
                String::new(),
                2,
                None,
            ));
        }
    }
    out.push(RenderedLine::empty());
    out
}

struct FittedCell {
    display: String,
    content: String,
    leading_pad: usize,
    trailing_pad: usize,
}

fn fit_table_cell(cell: &str, width: usize, right_align: bool) -> FittedCell {
    let mut clipped = String::new();
    let mut used = 0usize;
    for ch in cell.chars() {
        let ch_w = cell_width(ch);
        if used + ch_w > width {
            break;
        }
        clipped.push(ch);
        used += ch_w;
    }
    if text_width(cell) > width && width > 0 {
        clipped.pop();
        clipped.push('…');
    }
    let padding = width.saturating_sub(text_width(&clipped));
    let (leading_pad, trailing_pad) = if right_align {
        (padding, 0usize)
    } else {
        (0usize, padding)
    };
    let display = format!(
        "{}{}{}",
        " ".repeat(leading_pad),
        clipped,
        " ".repeat(trailing_pad)
    );
    FittedCell {
        display,
        content: clipped,
        leading_pad,
        trailing_pad,
    }
}
