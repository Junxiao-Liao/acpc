use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::Line;
use ratatui::widgets::Paragraph;
use unicode_width::UnicodeWidthStr;

use crate::tui_app::markdown::wrap_words;
use crate::tui_app::render::truncate_width;
use crate::tui_app::theme::{
    ok_color, row_focus_bg, text_color, text_muted_color, text_muted_style,
};
use crate::tui_app::ui_chrome::{
    HitMap, HitTarget, ScrollZone, current_choice_mark, full_row, render_scrollbar,
    scroll_to_selection,
};

const GUTTER_WIDTH: usize = 2;
const COLUMN_GAP: usize = 2;

pub(super) struct Choice {
    pub name: String,
    pub detail: String,
    pub is_current: bool,
}

pub(super) struct ChoiceList {
    pub choices: Vec<Choice>,
    pub selected: usize,
    pub scroll: usize,
    pub scrollbar_dragging: bool,
}

impl ChoiceList {
    pub(super) fn tallest_choice(&self, width: u16) -> usize {
        let width = usize::from(width.saturating_sub(1));
        self.choices
            .iter()
            .map(|choice| choice.selected_rows(width).len())
            .max()
            .unwrap_or_default()
    }

    pub(super) fn render(&self, frame: &mut Frame<'_>, area: Rect, hit_map: &mut HitMap) {
        let row_area_width = area.width.saturating_sub(1);
        let row_width = usize::from(row_area_width);
        let selected_rows = self
            .choices
            .get(self.selected)
            .map_or_default(|choice| choice.selected_rows(row_width));
        let viewport_rows = (usize::from(area.height) + 1)
            .saturating_sub(selected_rows.len())
            .max(1);
        let count = self.choices.len();
        let scroll = scroll_to_selection(self.scroll, self.selected, count, viewport_rows);
        let mut row = area.y;
        for (index, choice) in self.choices.iter().enumerate().skip(scroll) {
            if row >= area.bottom() {
                break;
            }
            let lines = if index == self.selected {
                selected_rows.clone()
            } else {
                vec![choice.row(row_width)]
            };
            let height = (lines.len() as u16).min(area.bottom() - row);
            let place = Rect::new(area.x, row, row_area_width, height);
            hit_map.push_target(place, HitTarget::PickerRow(index));
            frame.render_widget(Paragraph::new(lines), place);
            row += height;
        }
        if let Some(scrollbar) = render_scrollbar(
            frame,
            area,
            count,
            viewport_rows,
            scroll,
            self.scrollbar_dragging,
        ) {
            hit_map.push_scrollbar(ScrollZone::OverlayList, scrollbar);
        }
    }
}

impl Choice {
    fn selected_rows(&self, width: usize) -> Vec<Line<'static>> {
        let mark = current_choice_mark(self.is_current);
        let name = format!("{mark}{}", self.name);
        let color = text_muted_color();
        if GUTTER_WIDTH + name.width() + COLUMN_GAP + self.detail.width() <= width {
            return vec![full_row(true, width, &name, &self.detail, color, color)];
        }
        let indent = GUTTER_WIDTH + mark.width();
        let room = width.saturating_sub(indent).max(1);
        let names = wrap_words(&self.name, room)
            .into_iter()
            .enumerate()
            .map(|(index, row)| {
                let mark = current_choice_mark(index == 0 && self.is_current);
                let name = format!("{mark}{}", row.text);
                let mut line = full_row(true, width, &name, "", color, color);
                if index > 0
                    && let Some(marker) = line.spans.first_mut()
                {
                    marker.content = " ".repeat(GUTTER_WIDTH).into();
                }
                line
            });
        let detail_style = text_muted_style().bg(row_focus_bg());
        let details = wrap_words(&self.detail, room)
            .into_iter()
            .map(|row| Line::styled(format!("{:indent$}{:room$}", "", row.text), detail_style));
        names
            .chain(details.filter(|_| !self.detail.is_empty()))
            .collect()
    }

    fn row(&self, width: usize) -> Line<'static> {
        let color = if self.is_current {
            ok_color()
        } else {
            text_color()
        };
        let name = truncate_width(
            &format!("{}{}", current_choice_mark(self.is_current), self.name),
            width.saturating_sub(GUTTER_WIDTH),
        );
        let room = width.saturating_sub(GUTTER_WIDTH + name.width() + COLUMN_GAP);
        let detail = truncate_width(&self.detail, room);
        full_row(false, width, &name, &detail, color, text_muted_color())
    }
}
