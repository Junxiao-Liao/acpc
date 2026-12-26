use std::borrow::Cow;

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Clear, Paragraph};
use unicode_width::UnicodeWidthStr;

use crate::tui_app::markdown::wrap_words;
use crate::tui_app::theme::{
    accent_style, border_focus_color, focus_modifier, row_focus_bg, surface_bg, text_faint_color,
    text_muted_style,
};
use crate::tui_app::ui_chrome::{HitMap, render_scrollbar};

pub(super) struct PopupWindow {
    pub start: usize,
    pub visible: usize,
    pub height: u16,
}

pub(super) fn popup_window(
    anchor_y: u16,
    total: usize,
    focused: usize,
    detail_rows: usize,
    max_visible: usize,
    extra_rows: impl Fn(usize, usize) -> usize,
) -> PopupWindow {
    let mut visible = total.clamp(1, max_visible);
    loop {
        let start = focused.saturating_sub(visible.saturating_sub(1));
        let content = visible + extra_rows(start, visible) + 1 + detail_rows + 1;
        let height = content as u16 + 2;
        if height <= anchor_y || visible == 1 {
            return PopupWindow {
                start,
                visible,
                height,
            };
        }
        visible -= 1;
    }
}

pub(super) struct CompletionRowStyle {
    pub selected: bool,
    pub background: Color,
    pub focus: Modifier,
}

impl CompletionRowStyle {
    pub(super) fn new(selected: bool) -> Self {
        Self {
            selected,
            background: if selected {
                row_focus_bg()
            } else {
                surface_bg()
            },
            focus: if selected {
                focus_modifier()
            } else {
                Modifier::empty()
            },
        }
    }

    pub(super) fn marker_span(&self) -> Span<'static> {
        Span::styled(
            if self.selected { "▸ " } else { "  " },
            accent_style()
                .bg(self.background)
                .add_modifier(Modifier::BOLD | self.focus),
        )
    }

    pub(super) fn blank_span(&self, width: usize) -> Span<'static> {
        Span::styled(
            " ".repeat(width),
            Style::default()
                .bg(self.background)
                .add_modifier(self.focus),
        )
    }

    pub(super) fn filled_line(&self, mut spans: Vec<Span<'static>>, width: usize) -> Line<'static> {
        let used: usize = spans.iter().map(|span| span.content.as_ref().width()).sum();
        if used < width {
            spans.push(self.blank_span(width - used));
        }
        Line::from(spans)
    }
}

pub(super) fn popup_width(frame: &Frame<'_>, anchor: Rect, natural: usize) -> (u16, u16) {
    let area = frame.area();
    let maximum = area.width.saturating_sub(4).max(1);
    let minimum = 24.min(maximum);
    let width = (natural.min(u16::MAX as usize) as u16).clamp(minimum, maximum);
    let preferred = anchor.x.saturating_add(2);
    let x = if preferred.saturating_add(width) <= area.right() {
        preferred
    } else {
        area.right().saturating_sub(width)
    };
    (x, width.max(1))
}

pub(super) fn detail_lines(details: &[String], width: usize, maximum: usize) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    if width == 0 {
        return lines;
    }
    for detail in details {
        for row in wrap_words(detail, width).into_iter().map(|row| row.text) {
            if lines.len() >= maximum {
                return lines;
            }
            lines.push(muted_line(row));
        }
    }
    lines
}

pub(super) fn muted_line(text: String) -> Line<'static> {
    Line::from(Span::styled(text, text_muted_style().bg(surface_bg())))
}

pub(super) fn rule_line(width: usize) -> Line<'static> {
    Line::from(Span::styled(
        "─".repeat(width),
        Style::default().fg(text_faint_color()).bg(surface_bg()),
    ))
}

pub(super) fn open_popup(frame: &mut Frame<'_>, popup: Rect, hit_map: &mut HitMap) {
    frame.render_widget(Clear, popup);
    hit_map.mask_rect(popup);
}

pub(super) struct PopupRows {
    pub drawn: usize,
    pub start: usize,
    pub visible: usize,
    pub total: usize,
}

pub(super) fn render_popup_lines(
    frame: &mut Frame<'_>,
    popup: Rect,
    title: Cow<'static, str>,
    lines: Vec<Line<'static>>,
    rows: &PopupRows,
) {
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .style(Style::default().bg(surface_bg()))
        .border_style(Style::default().fg(border_focus_color()).bg(surface_bg()))
        .title(Span::styled(title, text_muted_style().bg(surface_bg())));
    frame.render_widget(Paragraph::new(lines).block(block), popup);
    let beside_rows = Rect::new(popup.x, popup.y + 1, popup.width, rows.drawn as u16);
    render_scrollbar(
        frame,
        beside_rows,
        rows.total,
        rows.visible,
        rows.start,
        false,
    );
}
