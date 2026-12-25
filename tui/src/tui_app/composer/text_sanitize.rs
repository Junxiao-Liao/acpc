use unicode_width::UnicodeWidthChar;

const TAB_STAND_IN: char = '\u{fdd0}';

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
    strip_ansi_escapes::strip_str(text.replace('\t', &TAB_STAND_IN.to_string()))
        .chars()
        .filter_map(|ch| match ch {
            TAB_STAND_IN => Some('\t'),
            '\n' => Some(ch),
            '\r' => None,
            c if c.is_control() => None,
            c => Some(c),
        })
        .collect()
}
