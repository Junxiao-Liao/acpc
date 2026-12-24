pub(crate) fn is_word_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

pub(crate) fn boundary_left(text: &str, cursor: usize) -> usize {
    let before = &text[..cursor];
    let chars: Vec<(usize, char)> = before.char_indices().collect();
    let mut pos = chars.len();
    while pos > 0 && chars[pos - 1].1.is_whitespace() {
        pos -= 1;
    }
    if pos == 0 {
        return 0;
    }
    let word_run = is_word_char(chars[pos - 1].1);
    while pos > 0 && !chars[pos - 1].1.is_whitespace() && is_word_char(chars[pos - 1].1) == word_run
    {
        pos -= 1;
    }
    chars.get(pos).map_or(0, |(idx, _)| *idx)
}

pub(crate) fn boundary_right(text: &str, cursor: usize) -> usize {
    let after = &text[cursor..];
    let chars: Vec<(usize, char)> = after.char_indices().collect();
    let mut pos = 0;
    if pos < chars.len() && !chars[pos].1.is_whitespace() {
        let word_run = is_word_char(chars[pos].1);
        while pos < chars.len()
            && !chars[pos].1.is_whitespace()
            && is_word_char(chars[pos].1) == word_run
        {
            pos += 1;
        }
    }
    while pos < chars.len() && chars[pos].1.is_whitespace() {
        pos += 1;
    }
    cursor + chars.get(pos).map_or(after.len(), |(idx, _)| *idx)
}
