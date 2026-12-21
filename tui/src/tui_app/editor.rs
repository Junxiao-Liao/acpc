use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use unicode_width::UnicodeWidthChar;

use crate::tui_app::theme::{
    EMPTY_GUTTER, FOCUS_GUTTER, accent_style, text_color, text_faint_color,
};
use crate::tui_app::word_boundary::{boundary_left, boundary_right};

const MAX_INLINE_PASTE_LINES: usize = 10;
const MAX_INLINE_PASTE_CHARS: usize = 1000;
const UNDO_CAP: usize = 200;

#[derive(Clone, Debug, Default)]
pub struct PasteChips {
    next_id: usize,
    entries: Vec<(String, std::sync::Arc<str>)>,
}

impl PasteChips {
    pub fn should_collapse(text: &str) -> bool {
        text.lines().count() > MAX_INLINE_PASTE_LINES
            || text.chars().count() > MAX_INLINE_PASTE_CHARS
    }

    pub fn register(&mut self, text: &str) -> String {
        self.next_id += 1;
        let line_count = text.lines().count();
        let token = if line_count > 1 {
            format!("[Pasted #{} · {} lines]", self.next_id, line_count)
        } else {
            format!(
                "[Pasted #{} · {} chars]",
                self.next_id,
                text.chars().count()
            )
        };
        self.entries
            .push((token.clone(), std::sync::Arc::from(text)));
        token
    }

    pub fn expand(&self, text: &str) -> String {
        let mut expanded = text.to_owned();
        for (token, content) in &self.entries {
            expanded = expanded.replace(token, content.as_ref());
        }
        expanded
    }

    pub fn clear(&mut self) {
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
pub struct ComposerEditor {
    text: String,
    cursor: usize,
    chips: PasteChips,
    undo: Vec<EditorSnapshot>,
    redo: Vec<EditorSnapshot>,
}

pub struct RenderedComposer {
    pub lines: Vec<Line<'static>>,
    pub cursor_col: u16,
    pub cursor_row: u16,
}

impl ComposerEditor {
    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn cursor(&self) -> usize {
        self.cursor
    }

    pub fn set_cursor(&mut self, cursor: usize) {
        self.cursor = cursor.min(self.text.len());
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    pub fn set_text(&mut self, value: String) {
        self.cursor = value.len();
        self.text = value;
    }

    pub fn clear(&mut self) {
        if !self.text.is_empty() {
            self.snapshot();
        }
        self.text.clear();
        self.cursor = 0;
        self.chips.clear();
    }

    pub fn take_trimmed(&mut self) -> String {
        let value = self.chips.expand(&self.text).trim().to_owned();
        self.clear();
        self.undo.clear();
        self.redo.clear();
        value
    }

    pub fn undo(&mut self) {
        if let Some(snapshot) = self.undo.pop() {
            self.redo.push(self.snapshot_value());
            self.restore(snapshot);
        }
    }

    pub fn redo(&mut self) {
        if let Some(snapshot) = self.redo.pop() {
            self.undo.push(self.snapshot_value());
            self.restore(snapshot);
        }
    }

    pub fn insert_char(&mut self, ch: char) {
        self.snapshot();
        self.text.insert(self.cursor, ch);
        self.cursor += ch.len_utf8();
    }

    pub fn insert_str(&mut self, value: &str) {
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

    pub fn backspace(&mut self) {
        if self.cursor == 0 {
            return;
        }
        self.snapshot();
        let prev = prev_char_boundary(&self.text, self.cursor);
        self.text.drain(prev..self.cursor);
        self.cursor = prev;
    }

    pub fn delete(&mut self) {
        if self.cursor >= self.text.len() {
            return;
        }
        self.snapshot();
        let next = next_char_boundary(&self.text, self.cursor);
        self.text.drain(self.cursor..next);
    }

    pub fn move_left(&mut self) {
        if self.cursor > 0 {
            self.cursor = prev_char_boundary(&self.text, self.cursor);
        }
    }

    pub fn move_right(&mut self) {
        if self.cursor < self.text.len() {
            self.cursor = next_char_boundary(&self.text, self.cursor);
        }
    }

    pub fn move_word_left(&mut self) {
        self.cursor = boundary_left(&self.text, self.cursor);
    }

    pub fn move_word_right(&mut self) {
        self.cursor = boundary_right(&self.text, self.cursor);
    }

    pub fn move_line_start(&mut self) {
        let start = self.text[..self.cursor]
            .rfind('\n')
            .map(|idx| idx + 1)
            .unwrap_or(0);
        self.cursor = start;
    }

    pub fn move_line_end(&mut self) {
        let end = self.text[self.cursor..]
            .find('\n')
            .map(|idx| self.cursor + idx)
            .unwrap_or(self.text.len());
        self.cursor = end;
    }

    pub fn move_document_end(&mut self) {
        self.cursor = self.text.len();
    }

    pub fn delete_word_back(&mut self) {
        let start = boundary_left(&self.text, self.cursor);
        if start < self.cursor {
            self.snapshot();
            self.text.drain(start..self.cursor);
            self.cursor = start;
        }
    }

    pub fn delete_word_forward(&mut self) {
        let end = boundary_right(&self.text, self.cursor);
        if end > self.cursor {
            self.snapshot();
            self.text.drain(self.cursor..end);
        }
    }

    pub fn is_on_first_line(&self) -> bool {
        !self.text[..self.cursor].contains('\n')
    }

    pub fn is_on_last_line(&self) -> bool {
        !self.text[self.cursor..].contains('\n')
    }

    pub fn move_up(&mut self) -> bool {
        let Some(prev_nl) = self.text[..self.cursor].rfind('\n') else {
            return false;
        };
        let col = self.text[prev_nl + 1..self.cursor].chars().count();
        let line_start = self.text[..prev_nl].rfind('\n').map(|i| i + 1).unwrap_or(0);
        self.cursor = byte_index_at_char_col(&self.text[line_start..prev_nl], col) + line_start;
        true
    }

    pub fn move_down(&mut self) -> bool {
        let Some(rel_nl) = self.text[self.cursor..].find('\n') else {
            return false;
        };
        let line_start = self.text[..self.cursor]
            .rfind('\n')
            .map(|i| i + 1)
            .unwrap_or(0);
        let col = self.text[line_start..self.cursor].chars().count();
        let next_start = self.cursor + rel_nl + 1;
        let next_end = self.text[next_start..]
            .find('\n')
            .map(|i| next_start + i)
            .unwrap_or(self.text.len());
        self.cursor = byte_index_at_char_col(&self.text[next_start..next_end], col) + next_start;
        true
    }

    pub fn visual_height(&self, width: usize, max_height: usize) -> u16 {
        let body_width = width.saturating_sub(2).max(1);
        let rows: usize = self
            .text
            .split('\n')
            .map(|line| wrap_chars(line, body_width).len())
            .sum();
        rows.clamp(1, max_height.max(1)) as u16
    }

    pub fn render(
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
            let chunks = wrap_chars(line, body_width);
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
                        let col_w: usize = chunk[..local_col]
                            .iter()
                            .map(|c| editor_char_width(*c))
                            .sum();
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
        let end = (scroll_top + visible).min(visual_rows.len());
        let lines = visual_rows[scroll_top..end]
            .iter()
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

    pub fn move_to_visual_position(&mut self, width: usize, height: usize, row: usize, col: usize) {
        let body_width = width.saturating_sub(2).max(1);
        let (cursor_line, cursor_char_col) = self.cursor_line_col();
        let mut visual_rows = Vec::new();
        let mut cursor_vrow = 0usize;
        for (line_idx, line) in self.text.split('\n').enumerate() {
            let chunks = wrap_chars(line, body_width);
            let mut char_start = 0usize;
            for (chunk_idx, chunk) in chunks.iter().enumerate() {
                let chunk_len = chunk.len();
                if line_idx == cursor_line
                    && cursor_char_col >= char_start
                    && cursor_char_col <= char_start + chunk_len
                {
                    cursor_vrow = visual_rows.len();
                }
                visual_rows.push((
                    line_idx,
                    char_start,
                    chunk.clone(),
                    chunk_idx + 1 == chunks.len(),
                ));
                char_start += chunk_len;
            }
        }
        if visual_rows.is_empty() {
            self.cursor = 0;
            return;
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
        let (line_idx, char_start, chunk, _) = &visual_rows[target_row];
        let target_width = col.saturating_sub(2);
        let mut used = 0usize;
        let mut char_col = 0usize;
        for ch in chunk {
            let ch_w = editor_char_width(*ch);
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
            .map(|idx| line_start + idx)
            .unwrap_or(self.text.len());
        let line_text = &self.text[line_start..line_end];
        self.cursor = line_start + byte_index_at_char_col(line_text, logical_col);
    }

    fn cursor_line_col(&self) -> (usize, usize) {
        let before = &self.text[..self.cursor];
        let line = before.bytes().filter(|&b| b == b'\n').count();
        let line_start = before.rfind('\n').map(|i| i + 1).unwrap_or(0);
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

fn byte_index_at_char_col(line: &str, col: usize) -> usize {
    line.char_indices()
        .nth(col)
        .map(|(idx, _)| idx)
        .unwrap_or(line.len())
}

fn editor_char_width(ch: char) -> usize {
    match ch {
        '\t' => 4,
        c if c.is_control() => 0,
        c => c.width().unwrap_or(0),
    }
}

fn wrap_chars(text: &str, max_width: usize) -> Vec<Vec<char>> {
    let mut rows = Vec::new();
    let mut current = Vec::new();
    let mut width = 0usize;
    for ch in text.chars() {
        let cw = editor_char_width(ch);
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
