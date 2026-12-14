use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use unicode_width::UnicodeWidthChar;

use crate::tui_app::selection::RenderedLine;
use crate::tui_app::theme::{
    ACCENT, CODE_COLOR, SURFACE_RAISED, TEXT, TEXT_FAINT, TEXT_MUTED, TEXT_STRONG, TOOL_COLOR,
};

pub struct RenderedMarkdown {
    pub lines: Vec<RenderedLine>,
    pub code_blocks: Vec<String>,
}

pub fn render_markdown_wrapped(text: &str, max_width: usize) -> RenderedMarkdown {
    let width = max_width.max(12);
    let mut lines = Vec::new();
    let mut code_blocks = Vec::new();
    let mut in_code_block = false;
    let mut current_code = String::new();

    for raw in text.lines() {
        let trimmed = raw.trim_start();
        if let Some(rest) = trimmed.strip_prefix("```") {
            if in_code_block {
                in_code_block = false;
                code_blocks.push(std::mem::take(&mut current_code));
                lines.push(RenderedLine::plain(
                    Line::from(Span::styled(
                        "  └────────────────────────",
                        Style::default().fg(TEXT_FAINT),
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
                                Style::default().fg(TEXT_MUTED).add_modifier(Modifier::BOLD),
                            ),
                            Span::styled(
                                "[copy]",
                                Style::default()
                                    .fg(TOOL_COLOR)
                                    .bg(SURFACE_RAISED)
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
                    Span::styled(gutter, Style::default().fg(TEXT_FAINT)),
                    Span::styled(chunk.clone(), Style::default().fg(CODE_COLOR)),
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
                    Style::default().fg(TEXT_FAINT),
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
                Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
                false,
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
                Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
                false,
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
                Style::default()
                    .fg(TEXT_STRONG)
                    .add_modifier(Modifier::BOLD | Modifier::UNDERLINED),
                false,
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
                Style::default()
                    .fg(TEXT_MUTED)
                    .add_modifier(Modifier::ITALIC),
                true,
            );
            continue;
        }
        if let Some(item) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
        {
            let indent_len = raw.len() - trimmed.len();
            let indent = " ".repeat(indent_len.min(8));
            let first_prefix = format!("  {indent}• ");
            let cont_prefix = format!("  {indent}  ");
            push_wrapped_styled(
                &mut lines,
                &first_prefix,
                &cont_prefix,
                item,
                width,
                Style::default().fg(TEXT),
                true,
            );
            continue;
        }
        if trimmed.starts_with('|') && trimmed.ends_with('|') {
            push_wrapped_styled(
                &mut lines,
                "  ",
                "  ",
                trimmed,
                width,
                Style::default().fg(TEXT_MUTED),
                false,
            );
            continue;
        }
        push_wrapped_styled(
            &mut lines,
            "  ",
            "  ",
            raw,
            width,
            Style::default().fg(TEXT),
            true,
        );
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
    parse_md_inline: bool,
) {
    let prefix_w = first_prefix.chars().count();
    let body_w = max_width.saturating_sub(prefix_w).max(8);
    let chunks = wrap_source_words(source, body_w);
    for (idx, chunk) in chunks.into_iter().enumerate() {
        let prefix = if idx == 0 { first_prefix } else { cont_prefix };
        let prefix_style = if prefix.contains('•') {
            Style::default().fg(ACCENT)
        } else {
            Style::default().fg(TEXT_FAINT)
        };
        let mut spans = vec![Span::styled(prefix.to_owned(), prefix_style)];
        if parse_md_inline {
            spans.extend(parse_inline(&chunk, base));
        } else {
            spans.push(Span::styled(chunk.clone(), base));
        }
        let plain_display: String = spans[1..]
            .iter()
            .map(|span| span.content.as_ref())
            .collect();
        out.push(RenderedLine::plain(
            Line::from(spans),
            plain_display,
            prefix.chars().count(),
            (idx > 0).then_some(" "),
        ));
    }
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
            let broken = wrap_source_plain(word.trim_end(), max_width);
            let last_idx = broken.len().saturating_sub(1);
            for (idx, part) in broken.into_iter().enumerate() {
                if idx == last_idx {
                    used = part.chars().map(|ch| ch.width().unwrap_or(1).max(1)).sum();
                    current = part;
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

fn parse_inline(text: &str, base: Style) -> Vec<Span<'static>> {
    let mut spans = Vec::new();
    let mut current = String::new();
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;

    while i < chars.len() {
        if chars[i] == '`'
            && let Some(end) = find_char(&chars, i + 1, '`')
        {
            flush(&mut spans, &mut current, base);
            let code: String = chars[i + 1..end].iter().collect();
            spans.push(Span::styled(
                code,
                Style::default().fg(CODE_COLOR).bg(SURFACE_RAISED),
            ));
            i = end + 1;
            continue;
        }
        if i + 1 < chars.len()
            && chars[i] == '*'
            && chars[i + 1] == '*'
            && let Some(end) = find_double(&chars, i + 2, '*')
        {
            flush(&mut spans, &mut current, base);
            let bold: String = chars[i + 2..end].iter().collect();
            spans.push(Span::styled(bold, base.add_modifier(Modifier::BOLD)));
            i = end + 2;
            continue;
        }
        if chars[i] == '*'
            && i + 1 < chars.len()
            && chars[i + 1] != ' '
            && let Some(end) = find_char(&chars, i + 1, '*')
        {
            flush(&mut spans, &mut current, base);
            let italic: String = chars[i + 1..end].iter().collect();
            spans.push(Span::styled(italic, base.add_modifier(Modifier::ITALIC)));
            i = end + 1;
            continue;
        }
        if chars[i] == '['
            && let Some(close_bracket) = find_char(&chars, i + 1, ']')
            && close_bracket + 1 < chars.len()
            && chars[close_bracket + 1] == '('
            && let Some(close_paren) = find_char(&chars, close_bracket + 2, ')')
        {
            flush(&mut spans, &mut current, base);
            let label: String = chars[i + 1..close_bracket].iter().collect();
            spans.push(Span::styled(
                label,
                Style::default()
                    .fg(TOOL_COLOR)
                    .add_modifier(Modifier::UNDERLINED),
            ));
            i = close_paren + 1;
            continue;
        }
        current.push(chars[i]);
        i += 1;
    }
    flush(&mut spans, &mut current, base);
    if spans.is_empty() {
        spans.push(Span::raw(""));
    }
    spans
}

fn flush(spans: &mut Vec<Span<'static>>, current: &mut String, style: Style) {
    if current.is_empty() {
        return;
    }
    let text = std::mem::take(current);
    let mut plain = String::new();
    let push_plain = |spans: &mut Vec<Span<'static>>, plain: &mut String| {
        if !plain.is_empty() {
            spans.push(Span::styled(std::mem::take(plain), style));
        }
    };
    for ch in text.chars() {
        if ch == ' ' {
            push_plain(spans, &mut plain);
            spans.push(Span::styled(" ", style.add_modifier(Modifier::BOLD)));
        } else {
            plain.push(ch);
        }
    }
    push_plain(spans, &mut plain);
}

fn find_char(chars: &[char], start: usize, target: char) -> Option<usize> {
    (start..chars.len()).find(|&idx| chars[idx] == target)
}

fn find_double(chars: &[char], start: usize, target: char) -> Option<usize> {
    (start..chars.len().saturating_sub(1))
        .find(|&idx| chars[idx] == target && chars[idx + 1] == target)
}
