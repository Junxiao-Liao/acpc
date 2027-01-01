use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};

use super::drawn_rows::{GUTTER_WIDTH, drawn_rows, first_visible_row, row_of_index};
use super::paste_pills::PastePills;
use crate::tui_app::theme::{
    EMPTY_GUTTER, FOCUS_GUTTER, accent_style, text_color, text_faint_color,
};
use crate::tui_app::word_boundary::{boundary_left, boundary_right, is_pill};

const UNDO_CAP: usize = 200;

#[derive(Clone, Copy, Default)]
struct Cursor {
    index: usize,
    wanted_column: Option<usize>,
}

impl From<usize> for Cursor {
    fn from(index: usize) -> Self {
        Self {
            index,
            wanted_column: None,
        }
    }
}

#[derive(Clone)]
struct EditorSnapshot {
    text: String,
    cursor: usize,
    pills: PastePills,
}

#[derive(Default, Clone)]
pub(crate) struct ComposerEditor {
    text: String,
    cursor: Cursor,
    pills: PastePills,
    undo: Vec<EditorSnapshot>,
    redo: Vec<EditorSnapshot>,
}

pub(crate) struct RenderedComposer {
    pub lines: Vec<Line<'static>>,
    pub cursor_col: u16,
    pub cursor_row: u16,
}

impl ComposerEditor {
    pub(crate) fn text(&self) -> &str {
        &self.text
    }

    pub(crate) fn cursor(&self) -> usize {
        self.cursor.index
    }

    pub(crate) fn set_cursor(&mut self, cursor: usize) {
        self.cursor = cursor.min(self.text.len()).into();
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    pub(crate) fn set_text(&mut self, value: String) {
        self.cursor = value.len().into();
        self.text = value;
    }

    pub(crate) fn insert_before_draft(&mut self, earlier: &str) {
        self.snapshot();
        let separator = if self.text.is_empty() { "" } else { "\n\n" };
        self.text.insert_str(0, &format!("{earlier}{separator}"));
        self.cursor = (self.cursor.index + earlier.len() + separator.len()).into();
    }

    pub(crate) fn clear(&mut self) {
        if !self.text.is_empty() {
            self.snapshot();
        }
        self.text.clear();
        self.cursor = 0.into();
        self.pills.clear();
    }

    pub(crate) fn expanded_text(&self) -> String {
        self.pills.expand(&self.text).trim().to_owned()
    }

    pub(crate) fn take_trimmed(&mut self) -> String {
        let value = self.expanded_text();
        self.clear();
        self.undo.clear();
        self.redo.clear();
        value
    }

    pub(crate) fn undo(&mut self) {
        if let Some(snapshot) = self.undo.pop() {
            self.redo.push(self.snapshot_value());
            self.restore(snapshot);
        }
    }

    pub(crate) fn redo(&mut self) {
        if let Some(snapshot) = self.redo.pop() {
            self.undo.push(self.snapshot_value());
            self.restore(snapshot);
        }
    }

    pub(crate) fn insert_char(&mut self, ch: char) {
        self.snapshot();
        self.text.insert(self.cursor.index, ch);
        self.cursor = (self.cursor.index + ch.len_utf8()).into();
    }

    pub(crate) fn insert_str(&mut self, value: &str) {
        let normalized = value.replace("\r\n", "\n").replace('\r', "\n");
        if normalized.is_empty() {
            return;
        }
        self.snapshot();
        let inserted = self
            .pills
            .pill_for(&normalized)
            .map_or(normalized, String::from);
        self.text.insert_str(self.cursor.index, &inserted);
        self.cursor = (self.cursor.index + inserted.len()).into();
    }

    pub(crate) fn backspace(&mut self) {
        if self.cursor.index == 0 {
            return;
        }
        self.snapshot();
        let prev = prev_char_boundary(&self.text, self.cursor.index);
        self.text.drain(prev..self.cursor.index);
        self.cursor = prev.into();
    }

    pub(crate) fn delete(&mut self) {
        if self.cursor.index >= self.text.len() {
            return;
        }
        self.snapshot();
        let next = next_char_boundary(&self.text, self.cursor.index);
        self.text.drain(self.cursor.index..next);
    }

    pub(crate) fn move_left(&mut self) {
        self.cursor = prev_char_boundary(&self.text, self.cursor.index).into();
    }

    pub(crate) fn move_right(&mut self) {
        self.cursor = next_char_boundary(&self.text, self.cursor.index).into();
    }

    pub(crate) fn move_word_left(&mut self) {
        self.cursor = boundary_left(&self.text, self.cursor.index).into();
    }

    pub(crate) fn move_word_right(&mut self) {
        self.cursor = boundary_right(&self.text, self.cursor.index).into();
    }

    pub(crate) fn move_line_start(&mut self) {
        let start = self.text[..self.cursor.index]
            .rfind('\n')
            .map_or(0, |idx| idx + 1);
        self.cursor = start.into();
    }

    pub(crate) fn move_line_end(&mut self) {
        let end = self.text[self.cursor.index..]
            .find('\n')
            .map_or(self.text.len(), |idx| self.cursor.index + idx);
        self.cursor = end.into();
    }

    pub(crate) fn move_document_end(&mut self) {
        self.cursor = self.text.len().into();
    }

    pub(crate) fn delete_word_back(&mut self) {
        let start = boundary_left(&self.text, self.cursor.index);
        if start < self.cursor.index {
            self.snapshot();
            self.text.drain(start..self.cursor.index);
            self.cursor = start.into();
        }
    }

    pub(crate) fn delete_word_forward(&mut self) {
        let end = boundary_right(&self.text, self.cursor.index);
        if end > self.cursor.index {
            self.snapshot();
            self.text.drain(self.cursor.index..end);
        }
    }

    pub(crate) fn move_up(&mut self, width: usize) -> bool {
        self.move_to_row(width, |row| row.checked_sub(1))
    }

    pub(crate) fn move_down(&mut self, width: usize) -> bool {
        self.move_to_row(width, |row| row.checked_add(1))
    }

    fn move_to_row(&mut self, width: usize, target: impl FnOnce(usize) -> Option<usize>) -> bool {
        let rows = drawn_rows(&self.text, width, &self.pills);
        let current = row_of_index(&rows, self.cursor.index);
        let Some((from, to)) = rows
            .get(current)
            .zip(target(current).and_then(|row| rows.get(row)))
        else {
            return false;
        };
        let column = self
            .cursor
            .wanted_column
            .unwrap_or_else(|| from.column_of(self.cursor.index, &self.pills));
        self.cursor = Cursor {
            index: to.index_nearest_to(column, &self.pills),
            wanted_column: Some(column),
        };
        true
    }

    pub(crate) fn visual_height(&self, width: usize, max_height: usize) -> u16 {
        drawn_rows(&self.text, width, &self.pills)
            .len()
            .clamp(1, max_height.max(1)) as u16
    }

    pub(crate) fn render(
        &self,
        width: usize,
        max_height: usize,
        focused: bool,
        placeholder: &str,
    ) -> RenderedComposer {
        let prompt_style = if focused {
            accent_style().add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(text_faint_color())
        };
        if self.text.is_empty() {
            return RenderedComposer {
                lines: vec![Line::from(vec![
                    Span::styled(FOCUS_GUTTER, prompt_style),
                    Span::styled(
                        placeholder.to_owned(),
                        Style::default().fg(text_faint_color()),
                    ),
                ])],
                cursor_col: GUTTER_WIDTH.min(width.saturating_sub(1)) as u16,
                cursor_row: 0,
            };
        }

        let rows = drawn_rows(&self.text, width, &self.pills);
        let cursor_row = row_of_index(&rows, self.cursor.index);
        let cursor_column = rows.get(cursor_row).map_or(0, |row| {
            GUTTER_WIDTH + row.column_of(self.cursor.index, &self.pills)
        });
        let scroll_top = first_visible_row(cursor_row, max_height);
        let lines = rows
            .iter()
            .enumerate()
            .skip(scroll_top)
            .take(max_height.max(1))
            .map(|(index, row)| {
                let gutter = if index == 0 {
                    FOCUS_GUTTER
                } else {
                    EMPTY_GUTTER
                };
                std::iter::once(Span::styled(gutter, prompt_style))
                    .chain(typed_spans(&row.characters, &self.pills))
                    .collect()
            })
            .collect();

        RenderedComposer {
            lines,
            cursor_col: cursor_column.min(width.saturating_sub(1)) as u16,
            cursor_row: (cursor_row - scroll_top) as u16,
        }
    }

    pub(crate) fn move_to_visual_position(
        &mut self,
        width: usize,
        height: usize,
        row: usize,
        col: usize,
    ) {
        let rows = drawn_rows(&self.text, width, &self.pills);
        let scroll_top = first_visible_row(row_of_index(&rows, self.cursor.index), height);
        let clicked = rows.get(scroll_top + row).or_else(|| rows.last());
        self.cursor = clicked
            .map_or(0, |row| {
                row.index_nearest_to(col.saturating_sub(GUTTER_WIDTH), &self.pills)
            })
            .into();
    }

    fn snapshot_value(&self) -> EditorSnapshot {
        EditorSnapshot {
            text: self.text.clone(),
            cursor: self.cursor.index,
            pills: self.pills.clone(),
        }
    }

    fn snapshot(&mut self) {
        self.cursor.wanted_column = None;
        self.undo.push(self.snapshot_value());
        if self.undo.len() > UNDO_CAP {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    fn restore(&mut self, snapshot: EditorSnapshot) {
        self.text = snapshot.text;
        self.cursor = snapshot.cursor.min(self.text.len()).into();
        while !self.text.is_char_boundary(self.cursor.index) {
            self.cursor.index -= 1;
        }
        self.pills = snapshot.pills;
    }
}

fn typed_spans<'a>(
    characters: &'a [char],
    pills: &'a PastePills,
) -> impl Iterator<Item = Span<'static>> + 'a {
    characters
        .chunk_by(|left, right| !is_pill(*left) && !is_pill(*right))
        .map(|run| {
            run.first()
                .and_then(|character| pills.label(*character))
                .map_or_else(
                    || Span::styled(printable(run), text_color()),
                    |label| Span::styled(label.to_owned(), accent_style()),
                )
        })
}

fn printable(characters: &[char]) -> String {
    characters
        .iter()
        .map(|character| match character {
            '\t' => "    ".to_owned(),
            control if control.is_control() => String::new(),
            other => other.to_string(),
        })
        .collect()
}

fn prev_char_boundary(text: &str, index: usize) -> usize {
    let mut i = index.saturating_sub(1);
    while i > 0 && !text.is_char_boundary(i) {
        i -= 1;
    }
    i
}

fn next_char_boundary(text: &str, index: usize) -> usize {
    let mut i = (index + 1).min(text.len());
    while i < text.len() && !text.is_char_boundary(i) {
        i += 1;
    }
    i
}
