use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};

use rust_i18n::t;

use super::editor_wrap::{
    byte_index_at_char_col, next_char_boundary, prev_char_boundary, wrap_typed_words,
};
use crate::strings::app;
use crate::tui_app::selection::cell_width;
use crate::tui_app::theme::{
    EMPTY_GUTTER, FOCUS_GUTTER, accent_style, text_color, text_faint_color,
};
use crate::tui_app::word_boundary::{boundary_left, boundary_right};

const MAX_INLINE_PASTE_LINES: usize = 10;
const MAX_INLINE_PASTE_CHARS: usize = 1000;
const UNDO_CAP: usize = 200;

#[derive(Clone, Debug, Default)]
pub(crate) struct PasteChips {
    next_id: usize,
    entries: Vec<(String, std::sync::Arc<str>)>,
}

impl PasteChips {
    pub(crate) fn should_collapse(text: &str) -> bool {
        text.lines().count() > MAX_INLINE_PASTE_LINES
            || text.chars().count() > MAX_INLINE_PASTE_CHARS
    }

    pub(crate) fn register(&mut self, text: &str) -> String {
        self.next_id += 1;
        let line_count = text.lines().count();
        let token = if line_count > 1 {
            t!(app::PASTED_LINES, id = self.next_id, count = line_count).into_owned()
        } else {
            t!(
                app::PASTED_CHARS,
                id = self.next_id,
                count = text.chars().count()
            )
            .into_owned()
        };
        self.entries
            .push((token.clone(), std::sync::Arc::from(text)));
        token
    }

    pub(crate) fn expand(&self, text: &str) -> String {
        let mut expanded = text.to_owned();
        for (token, content) in &self.entries {
            expanded = expanded.replace(token, content.as_ref());
        }
        expanded
    }

    pub(crate) fn clear(&mut self) {
        self.next_id = 0;
        self.entries.clear();
    }
}

#[derive(Clone)]
struct EditorSnapshot {
    text: String,
    cursor: usize,
    chips: PasteChips,
}

#[derive(Default, Clone)]
pub(crate) struct ComposerEditor {
    text: String,
    cursor: usize,
    chips: PasteChips,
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
        self.cursor
    }

    pub(crate) fn set_cursor(&mut self, cursor: usize) {
        self.cursor = cursor.min(self.text.len());
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    pub(crate) fn set_text(&mut self, value: String) {
        self.cursor = value.len();
        self.text = value;
    }

    pub(crate) fn insert_before_draft(&mut self, earlier: &str) {
        self.snapshot();
        let separator = if self.text.is_empty() { "" } else { "\n\n" };
        self.text.insert_str(0, &format!("{earlier}{separator}"));
        self.cursor += earlier.len() + separator.len();
    }

    pub(crate) fn clear(&mut self) {
        if !self.text.is_empty() {
            self.snapshot();
        }
        self.text.clear();
        self.cursor = 0;
        self.chips.clear();
    }

    pub(crate) fn take_trimmed(&mut self) -> String {
        let value = self.chips.expand(&self.text).trim().to_owned();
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
        self.text.insert(self.cursor, ch);
        self.cursor += ch.len_utf8();
    }

    pub(crate) fn insert_str(&mut self, value: &str) {
        let normalized = value.replace("\r\n", "\n").replace('\r', "\n");
        if normalized.is_empty() {
            return;
        }
        self.snapshot();
        if PasteChips::should_collapse(&normalized) {
            let token = self.chips.register(&normalized);
            self.text.insert_str(self.cursor, &token);
            self.cursor += token.len();
            return;
        }
        self.text.insert_str(self.cursor, &normalized);
        self.cursor += normalized.len();
    }

    pub(crate) fn backspace(&mut self) {
        if self.cursor == 0 {
            return;
        }
        self.snapshot();
        let prev = prev_char_boundary(&self.text, self.cursor);
        self.text.drain(prev..self.cursor);
        self.cursor = prev;
    }

    pub(crate) fn delete(&mut self) {
        if self.cursor >= self.text.len() {
            return;
        }
        self.snapshot();
        let next = next_char_boundary(&self.text, self.cursor);
        self.text.drain(self.cursor..next);
    }

    pub(crate) fn move_left(&mut self) {
        if self.cursor > 0 {
            self.cursor = prev_char_boundary(&self.text, self.cursor);
        }
    }

    pub(crate) fn move_right(&mut self) {
        if self.cursor < self.text.len() {
            self.cursor = next_char_boundary(&self.text, self.cursor);
        }
    }

    pub(crate) fn move_word_left(&mut self) {
        self.cursor = boundary_left(&self.text, self.cursor);
    }

    pub(crate) fn move_word_right(&mut self) {
        self.cursor = boundary_right(&self.text, self.cursor);
    }

    pub(crate) fn move_line_start(&mut self) {
        let start = self.text[..self.cursor]
            .rfind('\n')
            .map_or(0, |idx| idx + 1);
        self.cursor = start;
    }

    pub(crate) fn move_line_end(&mut self) {
        let end = self.text[self.cursor..]
            .find('\n')
            .map_or(self.text.len(), |idx| self.cursor + idx);
        self.cursor = end;
    }

    pub(crate) fn move_document_end(&mut self) {
        self.cursor = self.text.len();
    }

    pub(crate) fn delete_word_back(&mut self) {
        let start = boundary_left(&self.text, self.cursor);
        if start < self.cursor {
            self.snapshot();
            self.text.drain(start..self.cursor);
            self.cursor = start;
        }
    }

    pub(crate) fn delete_word_forward(&mut self) {
        let end = boundary_right(&self.text, self.cursor);
        if end > self.cursor {
            self.snapshot();
            self.text.drain(self.cursor..end);
        }
    }

    pub(crate) fn is_on_first_line(&self) -> bool {
        !self.text[..self.cursor].contains('\n')
    }

    pub(crate) fn is_on_last_line(&self) -> bool {
        !self.text[self.cursor..].contains('\n')
    }

    pub(crate) fn move_up(&mut self) -> bool {
        let Some(prev_nl) = self.text[..self.cursor].rfind('\n') else {
            return false;
        };
        let col = self.text[prev_nl + 1..self.cursor].chars().count();
        let line_start = self.text[..prev_nl].rfind('\n').map_or(0, |i| i + 1);
        self.cursor = byte_index_at_char_col(&self.text[line_start..prev_nl], col) + line_start;
        true
    }

    pub(crate) fn move_down(&mut self) -> bool {
        let Some(rel_nl) = self.text[self.cursor..].find('\n') else {
            return false;
        };
        let line_start = self.text[..self.cursor].rfind('\n').map_or(0, |i| i + 1);
        let col = self.text[line_start..self.cursor].chars().count();
        let next_start = self.cursor + rel_nl + 1;
        let next_end = self.text[next_start..]
            .find('\n')
            .map_or(self.text.len(), |i| next_start + i);
        self.cursor = byte_index_at_char_col(&self.text[next_start..next_end], col) + next_start;
        true
    }

    pub(crate) fn visual_height(&self, width: usize, max_height: usize) -> u16 {
        let body_width = width.saturating_sub(2).max(1);
        let rows: usize = self
            .text
            .split('\n')
            .map(|line| wrap_typed_words(line, body_width).len())
            .sum();
        rows.clamp(1, max_height.max(1)) as u16
    }

    pub(crate) fn render(
        &self,
        width: usize,
        max_height: usize,
        focused: bool,
        placeholder: &str,
    ) -> RenderedComposer {
        let body_width = width.saturating_sub(2).max(1);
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
                cursor_col: 2,
                cursor_row: 0,
            };
        }

        let (cursor_line, cursor_char_col) = self.cursor_line_col();
        let mut visual_rows: Vec<(bool, Vec<char>)> = Vec::new();
        let mut cursor_vrow = 0usize;
        let mut cursor_vcol = 2usize;

        for (line_idx, line) in self.text.split('\n').enumerate() {
            let chunks = wrap_typed_words(line, body_width);
            let mut char_start = 0usize;
            for (chunk_idx, chunk) in chunks.iter().enumerate() {
                let chunk_len = chunk.len();
                let is_first = line_idx == 0 && chunk_idx == 0;
                let is_last = chunk_idx + 1 == chunks.len();
                if line_idx == cursor_line {
                    let in_chunk = if cursor_char_col >= char_start
                        && cursor_char_col < char_start + chunk_len
                    {
                        Some(cursor_char_col - char_start)
                    } else if is_last && cursor_char_col == char_start + chunk_len {
                        Some(chunk_len)
                    } else {
                        None
                    };
                    if let Some(local_col) = in_chunk {
                        cursor_vrow = visual_rows.len();
                        let col_w: usize =
                            chunk.iter().take(local_col).map(|c| cell_width(*c)).sum();
                        cursor_vcol = 2 + col_w;
                    }
                }
                visual_rows.push((is_first, chunk.clone()));
                char_start += chunk_len;
            }
        }

        let visible = max_height.max(1);
        let scroll_top = if visual_rows.len() <= visible {
            0
        } else if cursor_vrow >= visible {
            cursor_vrow + 1 - visible
        } else {
            0
        };
        let lines = visual_rows
            .iter()
            .skip(scroll_top)
            .take(visible)
            .map(|(is_first, chunk)| {
                let gutter = if *is_first {
                    FOCUS_GUTTER
                } else {
                    EMPTY_GUTTER
                };
                let body: String = chunk
                    .iter()
                    .map(|ch| match ch {
                        '\t' => "    ".to_owned(),
                        c if c.is_control() => String::new(),
                        c => c.to_string(),
                    })
                    .collect();
                Line::from(vec![
                    Span::styled(gutter, prompt_style),
                    Span::styled(body, Style::default().fg(text_color())),
                ])
            })
            .collect();

        RenderedComposer {
            lines,
            cursor_col: (cursor_vcol as u16).min(width.saturating_sub(1) as u16),
            cursor_row: cursor_vrow.saturating_sub(scroll_top) as u16,
        }
    }

    pub(crate) fn move_to_visual_position(
        &mut self,
        width: usize,
        height: usize,
        row: usize,
        col: usize,
    ) {
        let body_width = width.saturating_sub(2).max(1);
        let (cursor_line, cursor_char_col) = self.cursor_line_col();
        let mut visual_rows = Vec::new();
        let mut cursor_vrow = 0usize;
        for (line_idx, line) in self.text.split('\n').enumerate() {
            let chunks = wrap_typed_words(line, body_width);
            let mut char_start = 0usize;
            for chunk in chunks {
                let chunk_len = chunk.len();
                if line_idx == cursor_line
                    && cursor_char_col >= char_start
                    && cursor_char_col <= char_start + chunk_len
                {
                    cursor_vrow = visual_rows.len();
                }
                visual_rows.push((line_idx, char_start, chunk));
                char_start += chunk_len;
            }
        }
        let visible = height.max(1);
        let scroll_top = if visual_rows.len() <= visible {
            0
        } else if cursor_vrow >= visible {
            cursor_vrow + 1 - visible
        } else {
            0
        };
        let target_row = (scroll_top + row).min(visual_rows.len().saturating_sub(1));
        let Some((line_idx, char_start, chunk)) = visual_rows.get(target_row) else {
            self.cursor = 0;
            return;
        };
        let target_width = col.saturating_sub(2);
        let mut used = 0usize;
        let mut char_col = 0usize;
        for ch in chunk {
            let ch_w = cell_width(*ch);
            if used + ch_w / 2 >= target_width {
                break;
            }
            used += ch_w;
            char_col += 1;
        }
        let logical_col = char_start + char_col;
        let line_start = self
            .text
            .split('\n')
            .take(*line_idx)
            .map(|line| line.len() + 1)
            .sum::<usize>();
        let line_end = self.text[line_start..]
            .find('\n')
            .map_or(self.text.len(), |idx| line_start + idx);
        let line_text = &self.text[line_start..line_end];
        self.cursor = line_start + byte_index_at_char_col(line_text, logical_col);
    }

    fn cursor_line_col(&self) -> (usize, usize) {
        let before = &self.text[..self.cursor];
        let line = before.bytes().filter(|&b| b == b'\n').count();
        let line_start = before.rfind('\n').map_or(0, |i| i + 1);
        let col = before[line_start..].chars().count();
        (line, col)
    }

    fn snapshot_value(&self) -> EditorSnapshot {
        EditorSnapshot {
            text: self.text.clone(),
            cursor: self.cursor,
            chips: self.chips.clone(),
        }
    }

    fn snapshot(&mut self) {
        self.undo.push(self.snapshot_value());
        if self.undo.len() > UNDO_CAP {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    fn restore(&mut self, snapshot: EditorSnapshot) {
        self.text = snapshot.text;
        self.cursor = snapshot.cursor.min(self.text.len());
        while !self.text.is_char_boundary(self.cursor) {
            self.cursor -= 1;
        }
        self.chips = snapshot.chips;
    }
}
