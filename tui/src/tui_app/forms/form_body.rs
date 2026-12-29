use std::ops::Range;

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use unicode_width::UnicodeWidthStr;

use crate::tui_app::hit_targets::{HitMap, HitTarget, ScrollZone};
use crate::tui_app::markdown::wrap_text;
use crate::tui_app::text_input::TextInput;
use crate::tui_app::theme::{
    EMPTY_GUTTER, FOCUS_GUTTER, accent_style, focus_modifier, notice_style, row_focus_bg,
    surface_bg, text_color, text_muted_style, title_style,
};
use crate::tui_app::ui_chrome::render_scrollbar;

const SIDE_MARGIN: usize = 1;
const ROWS_UNDER_A_KEPT_HEADING: usize = 3;

pub(super) struct FormRow<'a> {
    pub focused: bool,
    pub lead: String,
    pub lead_style: Option<Style>,
    pub label: &'a str,
    pub style: Style,
    pub description: Option<&'a str>,
    pub target: HitTarget,
}

pub(super) struct FormInputRow<'a> {
    pub focused: bool,
    pub edited: bool,
    pub lead: String,
    pub lead_style: Option<Style>,
    pub input: &'a TextInput,
    pub placeholder: &'a str,
    pub target: Option<HitTarget>,
}

pub(super) struct FormBody {
    width: usize,
    lines: Vec<(Line<'static>, Option<HitTarget>)>,
    heading: Range<usize>,
    focus: Range<usize>,
    text_cursor: Option<usize>,
}

impl FormBody {
    pub(super) fn new(width: u16) -> Self {
        Self {
            width: usize::from(width).saturating_sub(SIDE_MARGIN),
            lines: Vec::new(),
            heading: 0..0,
            focus: 0..0,
            text_cursor: None,
        }
    }

    pub(super) fn height(&self) -> usize {
        self.lines.len()
    }

    pub(super) fn push_blank(&mut self) {
        self.lines.push((Line::default(), None));
    }

    pub(super) fn push_text(&mut self, text: &str, style: Style) {
        for line in wrap_text(text, self.width.saturating_sub(SIDE_MARGIN)) {
            self.lines.push((with_margin(line, style), None));
        }
    }

    pub(super) fn push_heading(&mut self, text: &str) {
        let start = self.lines.len();
        self.push_text(text, title_style());
        self.heading = start..self.lines.len();
    }

    pub(super) fn push_row(&mut self, row: &FormRow<'_>) {
        let start = self.lines.len();
        let lead = format!(" {}{}", gutter(row.focused), row.lead);
        let indent = " ".repeat(lead.width());
        let text_width = self.width.saturating_sub(lead.width());
        let label_style = if row.focused {
            focused_style()
        } else {
            row.style
        };
        let lead_style = if row.focused {
            focused_style()
        } else {
            row.lead_style.unwrap_or_else(text_muted_style)
        };
        for (index, line) in wrap_text(row.label, text_width).into_iter().enumerate() {
            let lead = if index == 0 { &lead } else { &indent };
            let spans = vec![
                Span::styled(lead.clone(), lead_style),
                Span::styled(line, label_style),
            ];
            self.push_filled(spans, row.focused, Some(row.target.clone()));
        }
        let description = row.description.filter(|text| !text.trim().is_empty());
        for line in description
            .into_iter()
            .flat_map(|text| wrap_text(text, text_width))
        {
            let spans = vec![
                Span::raw(indent.clone()),
                Span::styled(line, notice_style()),
            ];
            self.push_filled(spans, row.focused, Some(row.target.clone()));
        }
        if row.focused {
            self.focus = start..self.lines.len();
        }
    }

    pub(super) fn push_input_row(&mut self, row: &FormInputRow<'_>) {
        let start = self.lines.len();
        let lead = format!(" {}{}", gutter(row.focused), row.lead);
        let lead_width = lead.width();
        let input_width = self.width.saturating_sub(lead_width + 1).max(1);
        let (lead_style, background) = if row.focused {
            (focused_style(), row_focus_bg())
        } else {
            (
                row.lead_style.unwrap_or_else(text_muted_style),
                surface_bg(),
            )
        };
        let mut spans = vec![Span::styled(lead, lead_style)];
        spans.extend(row.input.render_spans(
            row.edited,
            row.placeholder,
            false,
            input_width,
            background,
        ));
        self.push_filled(spans, row.focused, row.target.clone());
        if row.focused {
            self.focus = start..self.lines.len();
        }
        if row.edited {
            self.text_cursor = Some(lead_width + row.input.cursor_visual_col(input_width));
        }
    }

    fn push_filled(
        &mut self,
        mut spans: Vec<Span<'static>>,
        focused: bool,
        target: Option<HitTarget>,
    ) {
        if focused {
            let used = spans.iter().map(|span| span.content.width()).sum::<usize>();
            spans.push(Span::raw(" ".repeat(self.width.saturating_sub(used))));
            for span in &mut spans {
                span.style = span.style.bg(row_focus_bg());
            }
        }
        self.lines.push((Line::from(spans), target));
    }

    pub(super) fn render(
        self,
        frame: &mut Frame<'_>,
        area: Rect,
        scrolled_to: Option<usize>,
        scrollbar_dragging: bool,
        hit_map: &mut HitMap,
    ) {
        let height = usize::from(area.height);
        let kept_heading = if self.first_line(scrolled_to, height) > self.heading.start {
            self.heading
                .len()
                .min(height.saturating_sub(ROWS_UNDER_A_KEPT_HEADING))
        } else {
            0
        };
        let [heading_area, area] =
            Layout::vertical([Constraint::Length(kept_heading as u16), Constraint::Fill(1)])
                .areas(area);
        let shown_rows = height - kept_heading;
        let first_line = self.first_line(scrolled_to, shown_rows);
        let heading = self
            .lines
            .iter()
            .skip(self.heading.start)
            .take(kept_heading)
            .map(|(line, _)| line.clone())
            .collect::<Vec<_>>();
        frame.render_widget(Paragraph::new(heading), heading_area);
        hit_map.push_scroll_zone(area, ScrollZone::Form);
        let total = self.lines.len();
        let text_cursor = self
            .text_cursor
            .and_then(|column| Some((column, self.focus.start.checked_sub(first_line)?)));
        for ((line, target), row) in self.lines.into_iter().skip(first_line).zip(area.rows()) {
            frame.render_widget(line, row);
            if let Some(target) = target {
                hit_map.push_target(row, target);
            }
        }
        if let Some((column, row)) = text_cursor
            && row < shown_rows
        {
            frame.set_cursor_position((area.x + column as u16, area.y + row as u16));
        }
        if let Some(scrollbar) = render_scrollbar(
            frame,
            area,
            total,
            shown_rows,
            first_line,
            scrollbar_dragging,
        ) {
            hit_map.push_scrollbar(ScrollZone::Form, scrollbar);
        }
    }

    fn first_line(&self, scrolled_to: Option<usize>, height: usize) -> usize {
        match scrolled_to {
            Some(line) => line.min(self.lines.len().saturating_sub(height)),
            None => self.focus.end.saturating_sub(height).min(self.focus.start),
        }
    }
}

pub(super) fn with_margin(text: String, style: Style) -> Line<'static> {
    Line::from(vec![
        Span::raw(" ".repeat(SIDE_MARGIN)),
        Span::styled(text, style),
    ])
}

pub(super) fn plain_style() -> Style {
    Style::default().fg(text_color())
}

fn gutter(focused: bool) -> &'static str {
    if focused { FOCUS_GUTTER } else { EMPTY_GUTTER }
}

fn focused_style() -> Style {
    accent_style().add_modifier(Modifier::BOLD | focus_modifier())
}
