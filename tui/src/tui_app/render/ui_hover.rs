use ratatui::buffer::Buffer;

use crate::tui_app::theme::hover_style;
use crate::tui_app::ui_chrome::{HitMap, HitTarget};

pub(crate) fn apply_hover_highlight(
    buffer: &mut Buffer,
    hit_map: &HitMap,
    target: Option<&HitTarget>,
) {
    let drawn = target.map_or_default(|target| hit_map.drawn_rows_of(target));
    for position in drawn.iter().flat_map(|row| row.positions()) {
        if let Some(cell) = buffer.cell_mut(position) {
            cell.set_style(hover_style());
        }
    }
}
