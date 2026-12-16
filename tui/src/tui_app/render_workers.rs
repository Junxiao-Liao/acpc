use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use crate::tui_app::state::TuiState;
use crate::tui_app::theme::{
    accent_style, err_color, ok_color, text_faint_color, text_muted_color, text_muted_style,
    tool_color, warn_color,
};
use crate::tui_app::ui_chrome::{HitMap, ScrollZone, render_scrollbar};

pub fn render_workers(frame: &mut Frame<'_>, area: Rect, state: &TuiState, hit_map: &mut HitMap) {
    hit_map.push_scroll_zone(area, ScrollZone::Workers);
    let mut lines: Vec<Line<'static>> = Vec::new();
    if state.workers.is_empty() {
        lines.push(Line::from(Span::styled(
            " No active workers yet.",
            Style::default().fg(text_faint_color()),
        )));
    } else {
        for card in state.workers.values() {
            let (glyph, color) = match card.status.as_str() {
                "idle" | "completed" | "done" | "ok" => ("✓", ok_color()),
                "error" | "failed" => ("×", err_color()),
                "cancelled" => ("⊘", warn_color()),
                "waiting" | "pending" | "queued" => ("◌", text_muted_color()),
                _ => ("●", tool_color()),
            };
            lines.push(Line::from(vec![
                Span::styled(
                    format!(" {glyph} "),
                    Style::default().fg(color).add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    card.title.clone(),
                    accent_style().add_modifier(Modifier::BOLD),
                ),
            ]));
            if !card.summary.is_empty() {
                lines.push(Line::from(Span::styled(
                    format!("  {}", card.summary),
                    text_muted_style(),
                )));
            }
            lines.push(Line::raw(""));
        }
    }
    let header = Rect::new(area.x, area.y, area.width, 1);
    let list_area = Rect::new(
        area.x,
        area.y + 1,
        area.width,
        area.height.saturating_sub(1),
    );
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            " ▸ Workers",
            text_muted_style().add_modifier(Modifier::BOLD),
        ))),
        header,
    );
    let view_h = list_area.height as usize;
    let total = lines.len();
    let max_scroll = total.saturating_sub(view_h);
    let scroll = state.workers_scroll.min(max_scroll);
    let visible: Vec<Line<'static>> = lines.into_iter().skip(scroll).take(view_h).collect();
    frame.render_widget(
        Paragraph::new(visible),
        Rect::new(
            list_area.x,
            list_area.y,
            list_area.width.saturating_sub(1),
            list_area.height,
        ),
    );
    if let Some(sb) = render_scrollbar(
        frame,
        list_area,
        total,
        view_h,
        scroll,
        state.active_scrollbar_drag == Some(ScrollZone::Workers),
    ) {
        hit_map.push_scrollbar(ScrollZone::Workers, sb);
    }
}
