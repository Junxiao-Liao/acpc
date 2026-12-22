use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use unicode_segmentation::UnicodeSegmentation;

use rust_i18n::t;

use crate::strings::app;
use crate::tui_app::markdown_inline::{InlineAtom, parse_inline_atoms, wrap_atoms};
use crate::tui_app::markdown_table::render_table_rows;
use crate::tui_app::selection::{RenderedLine, grapheme_width, text_width};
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
                    t!(app::CODE_FALLBACK).into_owned()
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
                                t!(app::COPY_BUTTON),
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
            );
            continue;
        }
        if let Some(item) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
        {
            let indent_len = text_width(&raw[..raw.len() - trimmed.len()]);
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

fn push_wrapped_styled(
    out: &mut Vec<RenderedLine>,
    first_prefix: &str,
    cont_prefix: &str,
    source: &str,
    max_width: usize,
    base: Style,
) {
    let prefix_w = text_width(first_prefix);
    let body_w = max_width.saturating_sub(prefix_w).max(8);
    let atoms = parse_inline_atoms(source, base);
    let rows = wrap_atoms(&atoms, body_w);
    if rows.is_empty() {
        let prefix_cols = text_width(first_prefix);
        let prefix_style = Style::default().fg(text_faint_color());
        out.push(RenderedLine::plain(
            Line::from(vec![Span::styled(first_prefix.to_owned(), prefix_style)]),
            String::new(),
            prefix_cols,
            None,
        ));
        return;
    }
    for (idx, (row, join)) in rows.into_iter().enumerate() {
        let prefix = if idx == 0 { first_prefix } else { cont_prefix };
        let prefix_cols = text_width(prefix);
        let prefix_style = if prefix.contains('•') {
            accent_style()
        } else {
            Style::default().fg(text_faint_color())
        };
        let mut spans = vec![Span::styled(prefix.to_owned(), prefix_style)];
        let base_byte = row.first().map(|atom| atom.byte).unwrap_or(0);
        let mut col_to_source_range = vec![(0usize, 0usize); prefix_cols];
        let mut last_width = 0;
        for atom in &row {
            let start = atom.byte.saturating_sub(base_byte);
            let end = start + atom.text.len();
            if atom.width == 0 {
                let previous_start = col_to_source_range.len() - last_width;
                for (_, last_end) in &mut col_to_source_range[previous_start..] {
                    *last_end = end;
                }
                continue;
            }
            last_width = atom.width;
            col_to_source_range.extend(std::iter::repeat_n((start, end), atom.width));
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
            run.push_str(atom.text);
        }
        if !run.is_empty() {
            spans.push(Span::styled(run, run_style.unwrap_or(base)));
        }
        if spans.len() == 1 {
            spans.push(Span::raw(""));
        }
        let source_text = row_source_slice(source, &row);
        out.push(RenderedLine::mapped(
            Line::from(spans),
            source_text,
            prefix_cols,
            join,
            col_to_source_range,
        ));
    }
}

fn row_source_slice(source: &str, row: &[InlineAtom<'_>]) -> String {
    let Some(first) = row.first() else {
        return String::new();
    };
    let Some(last) = row.last() else {
        return String::new();
    };
    let start = first.byte.min(source.len());
    let end = (last.byte + last.text.len()).min(source.len());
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
    for grapheme in text.graphemes(true) {
        let cw = grapheme_width(grapheme);
        if !current.is_empty() && used + cw > max_width {
            rows.push(std::mem::take(&mut current));
            used = 0;
        }
        current.push_str(grapheme);
        used += cw;
    }
    rows.push(current);
    rows
}
