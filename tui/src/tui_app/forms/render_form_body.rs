use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::Line;
use ratatui::widgets::Paragraph;

use crate::tui_app::form_state::QuestionForm;
use crate::tui_app::ui_chrome::{HitMap, HitTarget, ScrollZone, render_scrollbar};

pub(super) type FormLine = (Line<'static>, Option<HitTarget>);

pub(super) struct FormBodyCanvas<'a, 'frame> {
    pub frame: &'a mut Frame<'frame>,
    pub area: Rect,
    pub hit_map: &'a mut HitMap,
    pub scrollbar_dragging: bool,
}

impl FormBodyCanvas<'_, '_> {
    pub(super) fn width(&self) -> usize {
        self.area.width as usize
    }

    pub(super) fn render_scrolled_lines(
        &mut self,
        lines: Vec<FormLine>,
        qform: &QuestionForm,
        focus_line: usize,
    ) -> usize {
        let area = self.area;
        let view_h = area.height as usize;
        let total = lines.len();
        let scroll = scroll_offset(qform, focus_line, total, view_h);
        self.hit_map.push_scroll_zone(area, ScrollZone::Form);

        let mut rendered = Vec::with_capacity(view_h);
        for (offset, (line, target)) in lines.into_iter().skip(scroll).take(view_h).enumerate() {
            if let Some(hit) = target {
                self.hit_map.push_target(
                    Rect::new(area.x, area.y + offset as u16, area.width, 1),
                    hit,
                );
            }
            rendered.push(line);
        }
        self.frame.render_widget(Paragraph::new(rendered), area);
        if let Some(scrollbar) = render_scrollbar(
            self.frame,
            area,
            total,
            view_h,
            scroll,
            self.scrollbar_dragging,
        ) {
            self.hit_map.push_scrollbar(ScrollZone::Form, scrollbar);
        }
        scroll
    }
}

fn scroll_offset(qform: &QuestionForm, focus_line: usize, total: usize, view_h: usize) -> usize {
    let scroll = qform.scroll.min(total.saturating_sub(view_h));
    if !qform.follow_focus {
        scroll
    } else if focus_line < scroll {
        focus_line
    } else if focus_line >= scroll + view_h {
        focus_line.saturating_add(1).saturating_sub(view_h)
    } else {
        scroll
    }
}
