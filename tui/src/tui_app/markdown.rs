use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};

use crate::tui_app::theme::{ACCENT, CODE_COLOR, TEXT, TEXT_FAINT, TEXT_MUTED};

pub fn render_markdown(text: &str) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    let mut in_code_block = false;

    for raw in text.lines() {
        let trimmed = raw.trim_start();
        if let Some(rest) = trimmed.strip_prefix("```") {
            if in_code_block {
                in_code_block = false;
                lines.push(Line::from(Span::styled(
                    "  └────",
                    Style::default().fg(TEXT_FAINT),
                )));
            } else {
                in_code_block = true;
                let lang = rest.trim();
                let header = if lang.is_empty() {
                    "  ┌─ code".to_owned()
                } else {
                    format!("  ┌─ {lang}")
                };
                lines.push(Line::from(Span::styled(
                    header,
                    Style::default().fg(TEXT_MUTED),
                )));
            }
            continue;
        }
        if in_code_block {
            lines.push(Line::from(vec![
                Span::styled("  │ ", Style::default().fg(TEXT_FAINT)),
                Span::styled(raw.to_owned(), Style::default().fg(CODE_COLOR)),
            ]));
            continue;
        }
        if trimmed.is_empty() {
            lines.push(Line::raw(""));
            continue;
        }
        if trimmed == "---" || trimmed == "***" || trimmed == "___" {
            lines.push(Line::from(Span::styled(
                "────────────────────────────────────────",
                Style::default().fg(TEXT_FAINT),
            )));
            continue;
        }
        if let Some(heading) = trimmed.strip_prefix("### ") {
            lines.push(Line::from(Span::styled(
                heading.to_owned(),
                Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
            )));
            continue;
        }
        if let Some(heading) = trimmed.strip_prefix("## ") {
            lines.push(Line::from(Span::styled(
                heading.to_owned(),
                Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
            )));
            continue;
        }
        if let Some(heading) = trimmed.strip_prefix("# ") {
            lines.push(Line::from(Span::styled(
                heading.to_owned(),
                Style::default()
                    .fg(ACCENT)
                    .add_modifier(Modifier::BOLD | Modifier::UNDERLINED),
            )));
            continue;
        }
        if let Some(quoted) = trimmed.strip_prefix("> ") {
            let mut spans = vec![Span::styled("│ ", Style::default().fg(TEXT_FAINT))];
            spans.extend(parse_inline(
                quoted,
                Style::default()
                    .fg(TEXT_MUTED)
                    .add_modifier(Modifier::ITALIC),
            ));
            lines.push(Line::from(spans));
            continue;
        }
        if let Some(item) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
        {
            let indent_len = raw.len() - trimmed.len();
            let indent = " ".repeat(indent_len);
            let mut spans = vec![Span::styled(
                format!("{indent}• "),
                Style::default().fg(ACCENT),
            )];
            spans.extend(parse_inline(item, Style::default().fg(TEXT)));
            lines.push(Line::from(spans));
            continue;
        }
        lines.push(Line::from(parse_inline(raw, Style::default().fg(TEXT))));
    }

    if lines.is_empty() {
        lines.push(Line::raw(""));
    }
    lines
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
            spans.push(Span::styled(code, Style::default().fg(CODE_COLOR)));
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
            && (i + 1 < chars.len() && chars[i + 1] != ' ')
            && let Some(end) = find_char(&chars, i + 1, '*')
        {
            flush(&mut spans, &mut current, base);
            let italic: String = chars[i + 1..end].iter().collect();
            spans.push(Span::styled(italic, base.add_modifier(Modifier::ITALIC)));
            i = end + 1;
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
    if !current.is_empty() {
        spans.push(Span::styled(std::mem::take(current), style));
    }
}

fn find_char(chars: &[char], start: usize, target: char) -> Option<usize> {
    (start..chars.len()).find(|&idx| chars[idx] == target)
}

fn find_double(chars: &[char], start: usize, target: char) -> Option<usize> {
    (start..chars.len().saturating_sub(1))
        .find(|&idx| chars[idx] == target && chars[idx + 1] == target)
}
