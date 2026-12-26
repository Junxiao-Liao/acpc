use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Modifier;
use ratatui::text::Span;
use unicode_width::UnicodeWidthStr;

use crate::tui_app::theme::{accent_style, surface_bg};
use crate::tui_app::ui_chrome::{HitMap, HitTarget};

const FIRST_COMMANDS: [&str; 4] = ["/connect", "/tiers", "/resume", "/help"];

pub(super) fn render_welcome(frame: &mut Frame<'_>, area: Rect, hit_map: &mut HitMap) {
    let row = Rect::new(area.x, area.y + 1, area.width, 1).intersection(area);
    if row.is_empty() {
        return;
    }
    let mut column = row.x + 1;
    for command in FIRST_COMMANDS {
        let chip = format!(" {command} ");
        let chip_area = Rect::new(column, row.y, chip.width() as u16, 1);
        if chip_area.right() > row.right() {
            break;
        }
        hit_map.push_target(chip_area, HitTarget::WelcomeAction(command));
        frame.render_widget(
            Span::styled(
                chip,
                accent_style().bg(surface_bg()).add_modifier(Modifier::BOLD),
            ),
            chip_area,
        );
        column = chip_area.right() + 1;
    }
}
