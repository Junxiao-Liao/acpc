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
        .map(|(idx, _)| idx)
        .unwrap_or(line.len())
}

pub(super) fn wrap_chars(text: &str, max_width: usize) -> Vec<Vec<char>> {
    let mut rows = Vec::new();
    let mut current = Vec::new();
    let mut width = 0usize;
    for ch in text.chars() {
        let cw = cell_width(ch);
        if !current.is_empty() && cw > 0 && width + cw > max_width {
            rows.push(std::mem::take(&mut current));
            width = 0;
        }
        current.push(ch);
        width += cw;
    }
    rows.push(current);
    rows
}
