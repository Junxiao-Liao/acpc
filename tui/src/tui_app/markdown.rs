use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use crate::tui_app::markdown_inline::{InlineAtom, parse_inline_atoms, wrap_atoms};
use crate::tui_app::selection::RenderedLine;
use crate::tui_app::theme::{
    accent_style, code_color, surface_bg, text_color, text_faint_color, text_muted_style,
    text_strong_style, tool_color,
};

pub struct RenderedMarkdown {
    pub lines: Vec<RenderedLine>,
    pub code_blocks: Vec<String>,
}

pub fn render_markdown_wrapped(text: &str, max_width: usize) -> RenderedMarkdown {
    let clean = crate::tui_app::text_sanitize::sanitize_terminal_text(text);
    let width = max_width.max(12);
    let mut lines = Vec::new();
    let mut code_blocks = Vec::new();
    let mut in_code_block = false;
    let mut current_code = String::new();
    let mut table_rows: Vec<String> = Vec::new();

    for raw in clean.lines() {
        let trimmed = raw.trim_start();
        if !in_code_block && trimmed.starts_with('|') && trimmed.ends_with('|') {
            table_rows.push(trimmed.to_owned());
            continue;
        }
        if !table_rows.is_empty() {
            lines.extend(render_table_rows(&table_rows, width));
            table_rows.clear();
        }
        if let Some(rest) = trimmed.strip_prefix("```") {
            if in_code_block {
                in_code_block = false;
                code_blocks.push(std::mem::take(&mut current_code));
                let rule_width = width.saturating_sub(4).clamp(8, 72);
                lines.push(RenderedLine::plain(
                    Line::from(Span::styled(
                        format!("  └{}", "─".repeat(rule_width)),
                        Style::default().fg(text_faint_color()),
                    )),
                    String::new(),
                    2,
                    None,
                ));
            } else {
                in_code_block = true;
                let current_block_idx = code_blocks.len();
                current_code.clear();
                let lang = rest.trim();
                let header_label = if lang.is_empty() {
                    "code".to_owned()
                } else {
                    lang.to_owned()
                };
                lines.push(
                    RenderedLine::plain(
                        Line::from(vec![
                            Span::styled(
                                format!("  ┌─ {header_label} "),
                                text_muted_style().add_modifier(Modifier::BOLD),
                            ),
                            Span::styled(
                                "[copy]",
                                Style::default()
                                    .fg(tool_color())
                                    .bg(surface_bg())
                                    .add_modifier(Modifier::BOLD),
                            ),
                        ]),
                        String::new(),
                        2,
                        None,
                    )
                    .with_copy_block(current_block_idx),
                );
            }
            continue;
        }
        if in_code_block {
            if !current_code.is_empty() {
                current_code.push('\n');
            }
            current_code.push_str(raw);
            let chunks = wrap_source_plain(raw, width.saturating_sub(4).max(8));
            for (idx, chunk) in chunks.into_iter().enumerate() {
                let gutter = if idx == 0 { "  │ " } else { "  ╎ " };
                let line = Line::from(vec![
                    Span::styled(gutter, Style::default().fg(text_faint_color())),
                    Span::styled(chunk.clone(), Style::default().fg(code_color())),
                ]);
                lines.push(RenderedLine::plain(line, chunk, 4, (idx > 0).then_some("")));
            }
            continue;
        }
        if trimmed.is_empty() {
            lines.push(RenderedLine::empty());
            continue;
        }
        if trimmed == "---" || trimmed == "***" || trimmed == "___" {
            let bar = "─".repeat(width.saturating_sub(4).min(48));
            lines.push(RenderedLine::plain(
                Line::from(Span::styled(
                    format!("  {bar}"),
                    Style::default().fg(text_faint_color()),
                )),
                "---".to_owned(),
                2,
                None,
            ));
            continue;
        }
        if let Some(heading) = trimmed.strip_prefix("### ") {
            push_wrapped_styled(
                &mut lines,
                "  ",
                "  ",
                heading,
                width,
                accent_style().add_modifier(Modifier::BOLD),
                true,
            );
            continue;
        }
        if let Some(heading) = trimmed.strip_prefix("## ") {
            push_wrapped_styled(
                &mut lines,
                "  ",
                "  ",
                heading,
                width,
                accent_style().add_modifier(Modifier::BOLD),
                true,
            );
            continue;
        }
        if let Some(heading) = trimmed.strip_prefix("# ") {
            push_wrapped_styled(
                &mut lines,
                "  ",
                "  ",
                heading,
                width,
                text_strong_style().add_modifier(Modifier::BOLD | Modifier::UNDERLINED),
                true,
            );
            continue;
        }
        if let Some(quoted) = trimmed.strip_prefix("> ") {
            push_wrapped_styled(
                &mut lines,
                "  │ ",
                "  │ ",
                quoted,
                width,
                text_muted_style().add_modifier(Modifier::ITALIC),
                true,
            );
            continue;
        }
        if let Some(item) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
        {
            let indent_len = raw[..raw.len() - trimmed.len()].width();
            let indent = " ".repeat(indent_len.min(8));
            let first_prefix = format!("  {indent}• ");
            let cont_prefix = format!("  {indent}  ");
            push_wrapped_styled(
                &mut lines,
                &first_prefix,
                &cont_prefix,
                item,
                width,
                Style::default().fg(text_color()),
                true,
            );
            continue;
        }
        push_wrapped_styled(
            &mut lines,
            "  ",
            "  ",
            raw,
            width,
            Style::default().fg(text_color()),
            true,
        );
    }

    if !table_rows.is_empty() {
        lines.extend(render_table_rows(&table_rows, width));
    }
    if in_code_block && !current_code.is_empty() {
        code_blocks.push(current_code);
    }
    if lines.is_empty() {
        lines.push(RenderedLine::empty());
    }
    RenderedMarkdown { lines, code_blocks }
}

fn render_table_rows(rows: &[String], max_width: usize) -> Vec<RenderedLine> {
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
            widths[col] = widths[col].max(cell.width()).min(32);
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
        let mut spans = vec![Span::styled("  ", Style::default().fg(text_faint_color()))];
        let mut plain = String::new();
        for (col, cell) in row.iter().enumerate() {
            if col > 0 {
                spans.push(Span::styled(" │ ", Style::default().fg(text_faint_color())));
                plain.push_str(" │ ");
            }
            let fitted = fit_table_cell(cell, widths[col], numeric[col] && row_idx > 0);
            plain.push_str(&fitted);
            let style = if row_idx == 0 {
                text_strong_style().add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(text_color())
            };
            spans.push(Span::styled(fitted, style));
        }
        out.push(RenderedLine::plain(Line::from(spans), plain, 2, None));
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

fn fit_table_cell(cell: &str, width: usize, right_align: bool) -> String {
    let mut clipped = String::new();
    let mut used = 0usize;
    for ch in cell.chars() {
        let ch_w = ch.width().unwrap_or(1).max(1);
        if used + ch_w > width {
            break;
        }
        clipped.push(ch);
        used += ch_w;
    }
    if cell.width() > width && width > 0 {
        clipped.pop();
        clipped.push('…');
    }
    let padding = width.saturating_sub(clipped.width());
    if right_align {
        format!("{}{}", " ".repeat(padding), clipped)
    } else {
        format!("{}{}", clipped, " ".repeat(padding))
    }
}

fn push_wrapped_styled(
    out: &mut Vec<RenderedLine>,
    first_prefix: &str,
    cont_prefix: &str,
    source: &str,
    max_width: usize,
    base: Style,
    parse_md_inline: bool,
) {
    let prefix_w = first_prefix.width();
    let body_w = max_width.saturating_sub(prefix_w).max(8);
    if parse_md_inline {
        let atoms = parse_inline_atoms(source, base);
        let rows = wrap_atoms(&atoms, body_w);
        if rows.is_empty() {
            let prefix_cols = first_prefix.width();
            let prefix_style = Style::default().fg(text_faint_color());
            out.push(RenderedLine::plain(
                Line::from(vec![Span::styled(first_prefix.to_owned(), prefix_style)]),
                String::new(),
                prefix_cols,
                None,
            ));
            return;
        }
        for (idx, row) in rows.into_iter().enumerate() {
            let prefix = if idx == 0 { first_prefix } else { cont_prefix };
            let prefix_cols = prefix.width();
            let prefix_style = if prefix.contains('•') {
                accent_style()
            } else {
                Style::default().fg(text_faint_color())
            };
            let mut spans = vec![Span::styled(prefix.to_owned(), prefix_style)];
            let mut col_to_source_byte = vec![0; prefix_cols];
            for atom in &row {
                for _ in 0..atom.width.max(1) {
                    col_to_source_byte.push(atom.byte);
                }
            }
            let mut run = String::new();
            let mut run_style = None;
            for atom in &row {
                if run_style != Some(atom.style) && !run.is_empty() {
                    spans.push(Span::styled(
                        std::mem::take(&mut run),
                        run_style.unwrap_or(base),
                    ));
                }
                if run_style != Some(atom.style) {
                    run_style = Some(atom.style);
                }
                run.push(atom.ch);
            }
            if !run.is_empty() {
                spans.push(Span::styled(run, run_style.unwrap_or(base)));
            }
            if spans.len() == 1 {
                spans.push(Span::raw(""));
            }
            let source_text = row_source_slice(source, &row);
            out.push(RenderedLine {
                line: Line::from(spans),
                source: source_text,
                gutter_cols: prefix_cols,
                join_with_previous: (idx > 0).then_some(" "),
                col_to_source_byte,
                copy_block: None,
                fold_key: None,
                worker_session: None,
            });
        }
        return;
    }
    let chunks = wrap_source_words(source, body_w);
    for (idx, chunk) in chunks.into_iter().enumerate() {
        let prefix = if idx == 0 { first_prefix } else { cont_prefix };
        let prefix_cols = prefix.width();
        let prefix_style = if prefix.contains('•') {
            accent_style()
        } else {
            Style::default().fg(text_faint_color())
        };
        let mut spans = vec![Span::styled(prefix.to_owned(), prefix_style)];
        spans.push(Span::styled(chunk.clone(), base));
        out.push(RenderedLine::plain(
            Line::from(spans),
            chunk,
            prefix_cols,
            (idx > 0).then_some(" "),
        ));
    }
}

fn row_source_slice(source: &str, row: &[InlineAtom]) -> String {
    let Some(first) = row.first() else {
        return String::new();
    };
    let Some(last) = row.last() else {
        return String::new();
    };
    let start = first.byte.min(source.len());
    let end = (last.byte + last.ch.len_utf8()).min(source.len());
    if start >= end {
        return String::new();
    }
    source[start..end].to_owned()
}

pub fn wrap_source_plain(text: &str, max_width: usize) -> Vec<String> {
    if text.is_empty() {
        return vec![String::new()];
    }
    let mut rows = Vec::new();
    let mut current = String::new();
    let mut used = 0usize;
    for ch in text.chars() {
        let cw = ch.width().unwrap_or(1).max(1);
        if !current.is_empty() && used + cw > max_width {
            rows.push(std::mem::take(&mut current));
            used = 0;
        }
        current.push(ch);
        used += cw;
    }
    rows.push(current);
    rows
}

fn wrap_source_words(text: &str, max_width: usize) -> Vec<String> {
    if text.is_empty() {
        return vec![String::new()];
    }
    let mut rows = Vec::new();
    let mut current = String::new();
    let mut used = 0usize;
    for word in text.split_inclusive(' ') {
        let w: usize = word.chars().map(|ch| ch.width().unwrap_or(1).max(1)).sum();
        if !current.is_empty() && used + w > max_width {
            rows.push(current.trim_end().to_owned());
            current.clear();
            used = 0;
        }
        if w > max_width && current.is_empty() {
            let had_trailing_space = word.ends_with(' ');
            let broken = wrap_source_plain(word.trim_end(), max_width);
            let last_idx = broken.len().saturating_sub(1);
            for (idx, part) in broken.into_iter().enumerate() {
                if idx == last_idx {
                    used = part.width();
                    current = part;
                    if had_trailing_space && used < max_width {
                        current.push(' ');
                        used += 1;
                    }
                } else {
                    rows.push(part);
                }
            }
        } else {
            current.push_str(word);
            used += w;
        }
    }
    if !current.is_empty() || rows.is_empty() {
        rows.push(current.trim_end().to_owned());
    }
    rows
}
