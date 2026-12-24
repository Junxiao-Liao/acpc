use ratatui::buffer::Buffer;
use ratatui::style::Modifier;

use crate::tui_app::theme::hover_bg;
use crate::tui_app::ui_chrome::{HitMap, HitTarget};

pub(crate) fn apply_hover_highlight(
    buffer: &mut Buffer,
    hit_map: &HitMap,
    target: Option<&HitTarget>,
) {
    let Some(target) = target else {
        return;
    };
    if matches!(target, HitTarget::Composer) {
        return;
    }
    let Some(rect) = hit_map.rect_for_target(target) else {
        return;
    };
    let area = buffer.area;
    if area.width == 0 || area.height == 0 {
        return;
    }
    let max_row = area.y + area.height - 1;
    let max_col = area.x + area.width - 1;
    let r_from = rect.y.clamp(area.y, max_row);
    let r_to = rect
        .y
        .saturating_add(rect.height)
        .saturating_sub(1)
        .clamp(area.y, max_row);
    let c_from = rect.x.clamp(area.x, max_col);
    let c_to = rect
        .x
        .saturating_add(rect.width)
        .saturating_sub(1)
        .clamp(area.x, max_col);
    for row in r_from..=r_to {
        let mut first_col = None;
        let mut last_col = None;
        for col in c_from..=c_to {
            if let Some(cell) = buffer.cell((col, row))
                && !cell.symbol().trim().is_empty()
            {
                first_col.get_or_insert(col);
                last_col = Some(col);
            }
        }
        let (Some(first_col), Some(last_col)) = (first_col, last_col) else {
            continue;
        };
        for col in first_col..=last_col {
            if let Some(cell) = buffer.cell_mut((col, row)) {
                if crate::tui_app::theme::active_theme()
                    == crate::tui_app::theme::ThemeId::HighContrast
                {
                    cell.modifier.insert(Modifier::REVERSED);
                } else {
                    cell.set_bg(hover_bg());
                }
            }
        }
    }
}
