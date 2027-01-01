use super::paste_pills::PastePills;
use crate::tui_app::word_boundary::is_pill;

pub(super) const GUTTER_WIDTH: usize = 2;

pub(super) struct DrawnRow {
    start: usize,
    pub(super) characters: Vec<char>,
    ends_line: bool,
}

impl DrawnRow {
    pub(super) fn column_of(&self, index: usize, pills: &PastePills) -> usize {
        self.positions(pills)
            .take_while(|(start, _, _)| *start < index)
            .map(|(_, _, width)| width)
            .sum()
    }

    pub(super) fn index_nearest_to(&self, column: usize, pills: &PastePills) -> usize {
        let places = || {
            self.positions(pills)
                .filter(|(start, _, width)| *width > 0 || *start == self.start)
        };
        places()
            .find(|(_, before, width)| before + width / 2 >= column)
            .or_else(|| places().last().filter(|_| !self.ends_line))
            .map_or_else(|| self.end(), |(start, _, _)| start)
    }

    fn positions(&self, pills: &PastePills) -> impl Iterator<Item = (usize, usize, usize)> {
        self.characters
            .iter()
            .scan((self.start, 0), |(next, column), character| {
                let width = pills.width_of(*character);
                let position = (*next, *column, width);
                *next += character.len_utf8();
                *column += width;
                Some(position)
            })
    }

    fn end(&self) -> usize {
        self.start
            + self
                .characters
                .iter()
                .map(|ch| ch.len_utf8())
                .sum::<usize>()
    }
}

pub(super) fn drawn_rows(text: &str, width: usize, pills: &PastePills) -> Vec<DrawnRow> {
    let text_width = width.saturating_sub(GUTTER_WIDTH + 1).max(1);
    let mut rows = Vec::new();
    let mut start = 0;
    for line in text.split('\n') {
        for characters in wrap_typed_words(line, text_width, pills) {
            let row = DrawnRow {
                start,
                characters,
                ends_line: false,
            };
            start = row.end();
            rows.push(row);
        }
        if let Some(last) = rows.last_mut() {
            last.ends_line = true;
        }
        start += 1;
    }
    rows
}

pub(super) fn row_of_index(rows: &[DrawnRow], index: usize) -> usize {
    rows.partition_point(|row| row.start <= index)
        .saturating_sub(1)
}

pub(super) fn first_visible_row(cursor_row: usize, visible_rows: usize) -> usize {
    (cursor_row + 1).saturating_sub(visible_rows.max(1))
}

fn wrap_typed_words(text: &str, max_width: usize, pills: &PastePills) -> Vec<Vec<char>> {
    let mut rows = Vec::new();
    let mut current = Vec::new();
    let mut width = 0usize;
    for ch in text.chars() {
        let cw = pills.width_of(ch);
        let exceeds_non_space = ch != ' ' && width + cw > max_width;
        let exceeds_trailing_space = ch == ' ' && width + cw > max_width + 1;
        if !current.is_empty() && cw > 0 && (exceeds_non_space || exceeds_trailing_space) {
            let break_at = if ch == ' ' || is_pill(ch) {
                current.len()
            } else {
                let word_start = current
                    .iter()
                    .rposition(|character| *character == ' ' || is_pill(*character))
                    .map_or(current.len(), |boundary| boundary + 1);
                let word_width: usize = current
                    .get(word_start..)
                    .unwrap_or_default()
                    .iter()
                    .map(|character| pills.width_of(*character))
                    .sum();
                let only_spaces_before = current
                    .get(..word_start)
                    .unwrap_or_default()
                    .iter()
                    .all(|c| *c == ' ');
                if word_width + cw > max_width || only_spaces_before {
                    current.len()
                } else {
                    word_start
                }
            };
            let word = current.split_off(break_at);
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
