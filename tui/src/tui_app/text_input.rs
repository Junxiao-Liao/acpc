use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::Span;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use crate::tui_app::theme::{accent_color, text_color, text_faint_color, user_color};

#[derive(Clone, Default, Debug, PartialEq, Eq)]
pub struct TextInput {
    text: String,
    cursor: usize,
}

impl TextInput {
    pub fn new(initial: impl Into<String>) -> Self {
        let text = initial.into();
        let cursor = text.len();
        Self { text, cursor }
    }

    pub fn value(&self) -> &str {
        &self.text
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    pub fn set_value(&mut self, value: impl Into<String>) {
        self.text = value.into();
        self.cursor = self.text.len();
    }

    pub fn clear(&mut self) {
        self.text.clear();
        self.cursor = 0;
    }

    pub fn insert_str(&mut self, value: &str) {
        let clean: String = value
            .chars()
            .map(|ch| if ch == '\n' || ch == '\r' { ' ' } else { ch })
            .collect();
        self.text.insert_str(self.cursor, &clean);
        self.cursor += clean.len();
    }

    pub fn handle_key(&mut self, key: KeyEvent) -> bool {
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
                KeyCode::Home | KeyCode::Char('a') => {
                    self.cursor = 0;
                    true
                }
                KeyCode::End | KeyCode::Char('e') => {
                    self.cursor = self.text.len();
                    true
                }
                KeyCode::Char('u') => {
                    if self.cursor > 0 {
                        self.text.drain(..self.cursor);
                        self.cursor = 0;
                    }
                    true
                }
                KeyCode::Char('k') => {
                    self.text.truncate(self.cursor);
                    true
                }
                KeyCode::Backspace | KeyCode::Char('w') => {
                    self.delete_word_back();
                    true
                }
                KeyCode::Delete => {
                    self.delete_word_forward();
                    true
                }
                _ => false,
            };
        }
        if key.modifiers.contains(KeyModifiers::ALT) {
            return match key.code {
                KeyCode::Left | KeyCode::Char('b') => {
                    self.move_word_left();
                    true
                }
                KeyCode::Right | KeyCode::Char('f') => {
                    self.move_word_right();
                    true
                }
                KeyCode::Backspace => {
                    self.delete_word_back();
                    true
                }
                KeyCode::Delete | KeyCode::Char('d') => {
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
                    let prev = prev_boundary(&self.text, self.cursor);
                    self.text.drain(prev..self.cursor);
                    self.cursor = prev;
                }
                true
            }
            KeyCode::Delete => {
                if self.cursor < self.text.len() {
                    let next = next_boundary(&self.text, self.cursor);
                    self.text.drain(self.cursor..next);
                }
                true
            }
            KeyCode::Char(ch) => {
                self.text.insert(self.cursor, ch);
                self.cursor += ch.len_utf8();
                true
            }
            _ => false,
        }
    }

    pub fn render_spans(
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
        let cursor_str = at_cursor
            .map(|ch| ch.to_string())
            .unwrap_or_else(|| " ".to_owned());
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

    pub fn cursor_visual_col(&self, max_width: usize) -> usize {
        if self.text.is_empty() {
            return 0;
        }
        let cursor_char_idx = self.text[..self.cursor].chars().count();
        let chars: Vec<char> = self.text.chars().collect();
        let budget = max_width.max(4);
        let (window_start, _) = visible_window(&chars, cursor_char_idx, budget);
        chars[window_start..cursor_char_idx.min(chars.len())]
            .iter()
            .map(|ch| ch.width().unwrap_or(0))
            .sum()
    }

    pub fn move_cursor_to_visual_col(&mut self, max_width: usize, col: usize) {
        let cursor_char_idx = self.text[..self.cursor].chars().count();
        let chars: Vec<char> = self.text.chars().collect();
        let budget = max_width.max(4);
        let (window_start, _) = visible_window(&chars, cursor_char_idx, budget);
        let mut used = 0usize;
        let mut char_idx = window_start;
        while char_idx < chars.len() {
            let ch_w = chars[char_idx].width().unwrap_or(1).max(1);
            if used + ch_w / 2 >= col || used + ch_w > budget {
                break;
            }
            used += ch_w;
            char_idx += 1;
        }
        self.cursor = chars[..char_idx].iter().collect::<String>().len();
    }

    fn move_word_left(&mut self) {
        let before = &self.text[..self.cursor];
        let trimmed = before.trim_end_matches(char::is_whitespace);
        self.cursor = trimmed
            .char_indices()
            .rev()
            .find(|(_, c)| c.is_whitespace())
            .map(|(idx, c)| idx + c.len_utf8())
            .unwrap_or(0);
    }

    fn move_word_right(&mut self) {
        let after = &self.text[self.cursor..];
        let mut offset = 0usize;
        for ch in after.chars() {
            if !ch.is_whitespace() {
                break;
            }
            offset += ch.len_utf8();
        }
        for ch in after[offset..].chars() {
            if ch.is_whitespace() {
                break;
            }
            offset += ch.len_utf8();
        }
        self.cursor = (self.cursor + offset).min(self.text.len());
    }

    fn delete_word_back(&mut self) {
        let before = &self.text[..self.cursor];
        let trimmed = before.trim_end_matches(char::is_whitespace);
        let start = trimmed
            .char_indices()
            .rev()
            .find(|(_, c)| c.is_whitespace())
            .map(|(idx, c)| idx + c.len_utf8())
            .unwrap_or(0);
        if start < self.cursor {
            self.text.drain(start..self.cursor);
            self.cursor = start;
        }
    }

    fn delete_word_forward(&mut self) {
        let after = &self.text[self.cursor..];
        let mut offset = 0usize;
        for ch in after.chars() {
            if !ch.is_whitespace() {
                break;
            }
            offset += ch.len_utf8();
        }
        for ch in after[offset..].chars() {
            if ch.is_whitespace() {
                break;
            }
            offset += ch.len_utf8();
        }
        if offset > 0 {
            let end = (self.cursor + offset).min(self.text.len());
            self.text.drain(self.cursor..end);
        }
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

fn visible_window(chars: &[char], cursor: usize, budget: usize) -> (usize, usize) {
    let total_w: usize = chars.iter().map(|ch| ch.width().unwrap_or(1).max(1)).sum();
    if total_w < budget {
        return (0, chars.len());
    }
    let mut start = 0usize;
    let mut width_before = 0usize;
    let cursor_clamped = cursor.min(chars.len());
    for ch in &chars[..cursor_clamped] {
        width_before += ch.width().unwrap_or(1).max(1);
    }
    let target_before = budget.saturating_sub(2);
    while start < cursor_clamped && width_before > target_before {
        width_before = width_before.saturating_sub(chars[start].width().unwrap_or(1).max(1));
        start += 1;
    }
    let mut end = start;
    let mut used = 0usize;
    while end < chars.len() {
        let cw = chars[end].width().unwrap_or(1).max(1);
        if used + cw + 1 > budget {
            break;
        }
        used += cw;
        end += 1;
    }
    (start, end)
}

fn truncate_width(text: &str, max_width: usize) -> String {
    if text.width() <= max_width {
        return text.to_owned();
    }
    let mut out = String::new();
    let mut used = 0usize;
    let limit = max_width.saturating_sub(1);
    for ch in text.chars() {
        let cw = ch.width().unwrap_or(1).max(1);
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
