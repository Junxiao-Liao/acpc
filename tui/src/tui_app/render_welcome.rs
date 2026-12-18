use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use unicode_width::UnicodeWidthStr;

use crate::tui_app::state::TuiState;
use crate::tui_app::theme::{
    accent_style, ok_color, surface_bg, text_faint_color, text_muted_style, text_strong_style,
    tool_color, warn_color,
};
use crate::tui_app::ui_chrome::{HitMap, HitTarget};

pub(super) fn render_welcome(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &TuiState,
    hit_map: &mut HitMap,
) {
    let model = state.controls.current_model.as_deref().unwrap_or("default");
    let harness_label = if state.harness.is_empty() {
        "none".to_owned()
    } else {
        format!("{} ({model})", state.harness)
    };
    let cwd = state.local_cwd.display().to_string();
    let quick_items = ["/setup", "/model", "/tiers", "/resume", "/help"];
    let mut quick_spans = vec![Span::raw("  ")];
    let mut chip_cols = Vec::new();
    let mut col = 2usize;
    for (idx, cmd) in quick_items.iter().enumerate() {
        if idx > 0 {
            quick_spans.push(Span::raw("  "));
            col += 2;
        }
        let chip = format!(" {cmd} ");
        let cw = chip.width();
        if col + cw <= area.width as usize {
            chip_cols.push((col, cw, *cmd));
            quick_spans.push(Span::styled(
                chip,
                accent_style().bg(surface_bg()).add_modifier(Modifier::BOLD),
            ));
            col += cw;
        }
    }

    let lines = vec![
        Line::raw(""),
        Line::from(vec![
            Span::raw("  "),
            Span::styled("acpc", accent_style().add_modifier(Modifier::BOLD)),
        ]),
        Line::raw(""),
        Line::from(vec![
            Span::styled("  Harness   ", Style::default().fg(text_faint_color())),
            Span::styled(harness_label, text_strong_style()),
        ]),
        Line::from(vec![
            Span::styled("  Tiers     ", Style::default().fg(text_faint_color())),
            Span::styled(state.tier_summary(), Style::default().fg(tool_color())),
        ]),
        Line::from(vec![
            Span::styled("  Workspace ", Style::default().fg(text_faint_color())),
            Span::styled(cwd, text_muted_style()),
        ]),
        Line::from(vec![
            Span::styled("  State     ", Style::default().fg(text_faint_color())),
            Span::styled(
                if state.session_connected {
                    "connected"
                } else {
                    "disconnected — launches on first send"
                },
                Style::default().fg(if state.session_connected {
                    ok_color()
                } else {
                    warn_color()
                }),
            ),
        ]),
        Line::raw(""),
        Line::from(quick_spans),
    ];
    for (row, line) in lines.into_iter().enumerate() {
        if row >= area.height as usize {
            break;
        }
        let row_area = Rect::new(area.x, area.y + row as u16, area.width, 1);
        if row == 8 {
            for (chip_col, chip_w, cmd) in &chip_cols {
                hit_map.push_target(
                    Rect::new(area.x + *chip_col as u16, row_area.y, *chip_w as u16, 1),
                    HitTarget::WelcomeAction(cmd),
                );
            }
        }
        frame.render_widget(Paragraph::new(line), row_area);
    }
}
