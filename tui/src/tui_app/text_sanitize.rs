use unicode_width::UnicodeWidthChar;

pub(crate) fn pad_display_width(text: &str, target: usize) -> String {
    let clean = sanitize_single_line(text);
    let mut out = String::new();
    let mut width = 0usize;
    for ch in clean.chars() {
        let cw = ch.width().unwrap_or(0);
        if width + cw > target {
            break;
        }
        out.push(ch);
        width += cw;
    }
    if width < target {
        out.push_str(&" ".repeat(target - width));
    }
    out
}

pub(crate) fn sanitize_single_line(text: &str) -> String {
    sanitize_terminal_text(text)
        .replace('\n', " ")
        .replace('\t', "    ")
}

pub(crate) fn sanitize_terminal_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\x1b' {
            if matches!(chars.peek(), Some('[')) {
                chars.next();
                for next in chars.by_ref() {
                    if ('@'..='~').contains(&next) {
                        break;
                    }
                }
            } else if matches!(chars.peek(), Some(']')) {
                chars.next();
                while let Some(next) = chars.next() {
                    if next == '\x07' || (next == '\x1b' && matches!(chars.peek(), Some('\\'))) {
                        if next == '\x1b' {
                            chars.next();
                        }
                        break;
                    }
                }
            }
            continue;
        }
        match ch {
            '\t' | '\n' => out.push(ch),
            '\r' => {}
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}
