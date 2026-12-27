use super::paste_pills::PastePills;
use crate::tui_app::word_boundary::is_pill;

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

pub(super) fn wrap_typed_words(text: &str, max_width: usize, pills: &PastePills) -> Vec<Vec<char>> {
    let mut rows = Vec::new();
    let mut current = Vec::new();
    let mut width = 0usize;
    for ch in text.chars() {
        let cw = pills.width_of(ch);
        if ch != ' ' && !current.is_empty() && cw > 0 && width + cw > max_width {
            let word_start = current
                .iter()
                .rposition(|character| *character == ' ' || is_pill(*character))
                .filter(|_| !is_pill(ch))
                .map_or(current.len(), |boundary| boundary + 1);
            let word = current.split_off(word_start);
            width = word
                .iter()
                .map(|character| pills.width_of(*character))
                .sum();
            rows.push(std::mem::replace(&mut current, word));
        }
        current.push(ch);
        width += cw;
    }
    rows.push(current);
    rows
}
