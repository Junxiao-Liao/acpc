use crate::tui_app::selection::cell_width;

pub(super) fn prev_char_boundary(text: &str, index: usize) -> usize {
    let mut i = index.saturating_sub(1);
    while i > 0 && !text.is_char_boundary(i) {
        i -= 1;
    }
    i
}

pub(super) fn next_char_boundary(text: &str, index: usize) -> usize {
    let mut i = (index + 1).min(text.len());
    while i < text.len() && !text.is_char_boundary(i) {
        i += 1;
    }
    i
}

pub(super) fn byte_index_at_char_col(line: &str, col: usize) -> usize {
    line.char_indices()
        .nth(col)
        .map_or(line.len(), |(idx, _)| idx)
}

pub(super) fn wrap_typed_words(text: &str, max_width: usize) -> Vec<Vec<char>> {
    let mut rows = Vec::new();
    let mut current = Vec::new();
    let mut width = 0usize;
    for ch in text.chars() {
        let cw = cell_width(ch);
        if ch != ' ' && !current.is_empty() && cw > 0 && width + cw > max_width {
            let word_start = current
                .iter()
                .rposition(|character| *character == ' ')
                .map_or(current.len(), |space| space + 1);
            let word = current.split_off(word_start);
            width = word.iter().map(|character| cell_width(*character)).sum();
            rows.push(std::mem::replace(&mut current, word));
        }
        current.push(ch);
        width += cw;
    }
    rows.push(current);
    rows
}
