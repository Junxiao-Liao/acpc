use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::Span;
use unicode_width::UnicodeWidthChar;

use crate::tui_app::theme::{accent_color, text_color, text_faint_color, user_color};
use crate::tui_app::word_boundary::{boundary_left, boundary_right};

const UNDO_CAP: usize = 200;

#[derive(Clone, Debug, PartialEq, Eq)]
struct TextInputSnapshot {
    text: String,
    cursor: usize,
}

#[derive(Clone, Default, Debug, PartialEq, Eq)]
pub(crate) struct TextInput {
    text: String,
    cursor: usize,
    undo: Vec<TextInputSnapshot>,
    redo: Vec<TextInputSnapshot>,
}

impl TextInput {
    pub(crate) fn new(initial: impl Into<String>) -> Self {
        let text = initial.into();
        let cursor = text.len();
        Self {
            text,
            cursor,
            undo: Vec::new(),
            redo: Vec::new(),
        }
    }

    pub(crate) fn value(&self) -> &str {
        &self.text
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    pub(crate) fn set_value(&mut self, value: impl Into<String>) {
        self.text = value.into();
        self.cursor = self.text.len();
        self.undo.clear();
        self.redo.clear();
    }

    pub(crate) fn clear(&mut self) {
        self.text.clear();
        self.cursor = 0;
        self.undo.clear();
        self.redo.clear();
    }

    pub(crate) fn insert_str(&mut self, value: &str) {
        let clean: String = value
            .chars()
            .map(|ch| if ch == '\n' || ch == '\r' { ' ' } else { ch })
            .collect();
        if clean.is_empty() {
            return;
        }
        self.snapshot();
        self.text.insert_str(self.cursor, &clean);
        self.cursor += clean.len();
    }

    pub(crate) fn handle_key(&mut self, key: KeyEvent) -> bool {
        if key.modifiers.contains(KeyModifiers::CONTROL) {
            return match key.code {
                KeyCode::Left => {
                    self.move_word_left();
                    true
                }
                KeyCode::Right => {
                    self.move_word_right();
                    true
                }
                KeyCode::Home => {
                    self.cursor = 0;
                    true
                }
                KeyCode::End => {
                    self.cursor = self.text.len();
                    true
                }
                KeyCode::Backspace => {
                    self.delete_word_back();
                    true
                }
                KeyCode::Delete => {
                    self.delete_word_forward();
                    true
                }
                KeyCode::Char('w') | KeyCode::Char('h') => {
                    self.delete_word_back();
                    true
                }
                KeyCode::Char('z') if key.modifiers.contains(KeyModifiers::SHIFT) => {
                    self.redo();
                    true
                }
                KeyCode::Char('z') => {
                    self.undo();
                    true
                }
                KeyCode::Char('Z') => {
                    self.redo();
                    true
                }
                KeyCode::Char('y') => {
                    self.redo();
                    true
                }
                _ => false,
            };
        }
        if key.modifiers.contains(KeyModifiers::ALT) {
            return match key.code {
                KeyCode::Left => {
                    self.move_word_left();
                    true
                }
                KeyCode::Right => {
                    self.move_word_right();
                    true
                }
                KeyCode::Backspace => {
                    self.delete_word_back();
                    true
                }
                KeyCode::Delete => {
                    self.delete_word_forward();
                    true
                }
                KeyCode::Char('d') => {
                    self.delete_word_forward();
                    true
                }
                _ => false,
            };
        }
        match key.code {
            KeyCode::Left => {
                if self.cursor > 0 {
                    self.cursor = prev_boundary(&self.text, self.cursor);
                }
                true
            }
            KeyCode::Right => {
                if self.cursor < self.text.len() {
                    self.cursor = next_boundary(&self.text, self.cursor);
                }
                true
            }
            KeyCode::Home => {
                self.cursor = 0;
                true
            }
            KeyCode::End => {
                self.cursor = self.text.len();
                true
            }
            KeyCode::Backspace => {
                if self.cursor > 0 {
                    self.snapshot();
                    let prev = prev_boundary(&self.text, self.cursor);
                    self.text.drain(prev..self.cursor);
                    self.cursor = prev;
                }
                true
            }
            KeyCode::Delete => {
                if self.cursor < self.text.len() {
                    self.snapshot();
                    let next = next_boundary(&self.text, self.cursor);
                    self.text.drain(self.cursor..next);
                }
                true
            }
            KeyCode::Char(ch) => {
                self.snapshot();
                self.text.insert(self.cursor, ch);
                self.cursor += ch.len_utf8();
                true
            }
            _ => false,
        }
    }

    pub(crate) fn render_spans(
        &self,
        focused: bool,
        placeholder: &str,
        masked: bool,
        max_width: usize,
        bg: Color,
    ) -> Vec<Span<'static>> {
        let display_text = if masked {
            "•".repeat(self.text.chars().count())
        } else {
            self.text.clone()
        };
        if display_text.is_empty() {
            if focused {
                return vec![
                    Span::styled(
                        " ",
                        Style::default()
                            .fg(crate::tui_app::theme::on_accent_color())
                            .bg(accent_color())
                            .add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(
                        truncate_width(placeholder, max_width.saturating_sub(1)),
                        Style::default().fg(text_faint_color()).bg(bg),
                    ),
                ];
            }
            return vec![Span::styled(
                truncate_width(placeholder, max_width),
                Style::default().fg(text_faint_color()).bg(bg),
            )];
        }
        if !focused {
            return vec![Span::styled(
                truncate_width(&display_text, max_width),
                Style::default().fg(text_color()).bg(bg),
            )];
        }
        let cursor_char_idx = self.text[..self.cursor].chars().count();
        let chars: Vec<char> = display_text.chars().collect();
        let budget = max_width.max(4);
        let (window_start, window_end) = visible_window(&chars, cursor_char_idx, budget);
        let before: String = chars[window_start..cursor_char_idx.min(window_end)]
            .iter()
            .collect();
        let at_cursor = chars.get(cursor_char_idx).copied();
        let after: String = if cursor_char_idx < window_end {
            chars[(cursor_char_idx + 1).min(window_end)..window_end]
                .iter()
                .collect()
        } else {
            String::new()
        };
        let mut spans = Vec::new();
        if !before.is_empty() {
            spans.push(Span::styled(
                before,
                Style::default().fg(user_color()).bg(bg),
            ));
        }
        let cursor_str = at_cursor.map_or_else(|| " ".to_owned(), |ch| ch.to_string());
        spans.push(Span::styled(
            cursor_str,
            Style::default()
                .fg(crate::tui_app::theme::on_accent_color())
                .bg(accent_color())
                .add_modifier(Modifier::BOLD),
        ));
        if !after.is_empty() {
            spans.push(Span::styled(
                after,
                Style::default().fg(user_color()).bg(bg),
            ));
        }
        spans
    }

    pub(crate) fn cursor_visual_col(&self, max_width: usize) -> usize {
        if self.text.is_empty() {
            return 0;
        }
        let cursor_char_idx = self.text[..self.cursor].chars().count();
        let chars: Vec<char> = self.text.chars().collect();
        let budget = max_width.max(4);
        let (window_start, _) = visible_window(&chars, cursor_char_idx, budget);
        chars[window_start..cursor_char_idx.min(chars.len())]
            .iter()
            .map(|ch| input_char_width(*ch))
            .sum()
    }

    pub(crate) fn move_cursor_to_visual_col(&mut self, max_width: usize, col: usize) {
        let cursor_char_idx = self.text[..self.cursor].chars().count();
        let chars: Vec<char> = self.text.chars().collect();
        let budget = max_width.max(4);
        let (window_start, _) = visible_window(&chars, cursor_char_idx, budget);
        let mut used = 0usize;
        let mut char_idx = window_start;
        while char_idx < chars.len() {
            let ch_w = input_char_width(chars[char_idx]);
            if used + ch_w / 2 >= col || used + ch_w > budget {
                break;
            }
            used += ch_w;
            char_idx += 1;
        }
        self.cursor = chars[..char_idx].iter().collect::<String>().len();
    }

    fn move_word_left(&mut self) {
        self.cursor = boundary_left(&self.text, self.cursor);
    }

    fn move_word_right(&mut self) {
        self.cursor = boundary_right(&self.text, self.cursor);
    }

    fn delete_word_back(&mut self) {
        let start = boundary_left(&self.text, self.cursor);
        if start < self.cursor {
            self.snapshot();
            self.text.drain(start..self.cursor);
            self.cursor = start;
        }
    }

    fn delete_word_forward(&mut self) {
        let end = boundary_right(&self.text, self.cursor);
        if end > self.cursor {
            self.snapshot();
            self.text.drain(self.cursor..end);
        }
    }

    fn undo(&mut self) {
        if let Some(snapshot) = self.undo.pop() {
            self.redo.push(self.snapshot_value());
            self.restore(snapshot);
        }
    }

    fn redo(&mut self) {
        if let Some(snapshot) = self.redo.pop() {
            self.undo.push(self.snapshot_value());
            self.restore(snapshot);
        }
    }

    fn snapshot_value(&self) -> TextInputSnapshot {
        TextInputSnapshot {
            text: self.text.clone(),
            cursor: self.cursor,
        }
    }

    fn snapshot(&mut self) {
        self.undo.push(self.snapshot_value());
        if self.undo.len() > UNDO_CAP {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    fn restore(&mut self, snapshot: TextInputSnapshot) {
        self.text = snapshot.text;
        self.cursor = snapshot.cursor.min(self.text.len());
    }
}

fn prev_boundary(text: &str, idx: usize) -> usize {
    let mut i = idx.saturating_sub(1);
    while i > 0 && !text.is_char_boundary(i) {
        i -= 1;
    }
    i
}

fn next_boundary(text: &str, idx: usize) -> usize {
    let mut i = (idx + 1).min(text.len());
    while i < text.len() && !text.is_char_boundary(i) {
        i += 1;
    }
    i
}

fn input_char_width(ch: char) -> usize {
    if ch == '\t' {
        4
    } else {
        ch.width().unwrap_or(0)
    }
}

fn input_text_width(text: &str) -> usize {
    text.chars().map(input_char_width).sum()
}

fn visible_window(chars: &[char], cursor: usize, budget: usize) -> (usize, usize) {
    let total_w: usize = chars.iter().map(|ch| input_char_width(*ch)).sum();
    if total_w < budget {
        return (0, chars.len());
    }
    let mut start = 0usize;
    let mut width_before = 0usize;
    let cursor_clamped = cursor.min(chars.len());
    for ch in &chars[..cursor_clamped] {
        width_before += input_char_width(*ch);
    }
    let target_before = budget.saturating_sub(2);
    while start < cursor_clamped && width_before > target_before {
        width_before = width_before.saturating_sub(input_char_width(chars[start]));
        start += 1;
    }
    let mut end = start;
    let mut used = 0usize;
    while end < chars.len() {
        let cw = input_char_width(chars[end]);
        if used + cw + 1 > budget {
            break;
        }
        used += cw;
        end += 1;
    }
    (start, end)
}

fn truncate_width(text: &str, max_width: usize) -> String {
    if input_text_width(text) <= max_width {
        return text.to_owned();
    }
    let mut out = String::new();
    let mut used = 0usize;
    let limit = max_width.saturating_sub(1);
    for ch in text.chars() {
        let cw = input_char_width(ch);
        if used + cw > limit {
            break;
        }
        out.push(ch);
        used += cw;
    }
    if max_width > 0 {
        out.push('…');
    }
    out
}
