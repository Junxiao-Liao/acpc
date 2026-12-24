use ratatui::buffer::Buffer;
use ratatui::style::Modifier;
use unicode_width::UnicodeWidthStr;

use crate::tui_app::selection::trim_copied_edges;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ScreenSelection {
    pub anchor_row: u16,
    pub anchor_col: u16,
    pub focus_row: u16,
    pub focus_col: u16,
    pub dragging: bool,
    pub bounds: ratatui::layout::Rect,
}

impl ScreenSelection {
    pub(crate) fn start(row: u16, col: u16, bounds: ratatui::layout::Rect) -> Self {
        Self {
            anchor_row: row,
            anchor_col: col,
            focus_row: row,
            focus_col: col,
            dragging: true,
            bounds,
        }
    }

    fn clamped(&self, row: u16, col: u16) -> (u16, u16) {
        if self.bounds.width == 0 || self.bounds.height == 0 {
            return (row, col);
        }
        let max_row = self.bounds.y + self.bounds.height - 1;
        let max_col = self.bounds.x + self.bounds.width - 1;
        (
            row.clamp(self.bounds.y, max_row),
            col.clamp(self.bounds.x, max_col),
        )
    }

    pub(crate) fn update(&mut self, row: u16, col: u16) {
        let (row, col) = self.clamped(row, col);
        self.focus_row = row;
        self.focus_col = col;
    }

    pub(crate) fn finish(&mut self, row: u16, col: u16) {
        let (row, col) = self.clamped(row, col);
        self.focus_row = row;
        self.focus_col = col;
        self.dragging = false;
    }

    pub(crate) fn is_non_empty(&self) -> bool {
        self.anchor_row != self.focus_row || self.anchor_col != self.focus_col
    }

    pub(crate) fn ordered(&self) -> ((u16, u16), (u16, u16)) {
        if (self.anchor_row, self.anchor_col) <= (self.focus_row, self.focus_col) {
            (
                (self.anchor_row, self.anchor_col),
                (self.focus_row, self.focus_col),
            )
        } else {
            (
                (self.focus_row, self.focus_col),
                (self.anchor_row, self.anchor_col),
            )
        }
    }
}

pub(crate) fn apply_screen_highlight(buffer: &mut Buffer, selection: Option<&ScreenSelection>) {
    let Some(sel) = selection.filter(|s| s.is_non_empty()) else {
        return;
    };
    let area = buffer.area;
    if area.width == 0 || area.height == 0 {
        return;
    }
    let ((start_row, start_col), (end_row, end_col)) = sel.ordered();
    let bounds = sel.bounds;
    let (region_y, region_height, region_x, region_width) =
        if bounds.width == 0 || bounds.height == 0 {
            (area.y, area.height, area.x, area.width)
        } else {
            (bounds.y, bounds.height, bounds.x, bounds.width)
        };
    let max_row = (region_y + region_height.saturating_sub(1)).min(area.y + area.height - 1);
    let max_col = (region_x + region_width.saturating_sub(1)).min(area.x + area.width - 1);
    let min_row = region_y.max(area.y);
    let min_col = region_x.max(area.x);
    let r_from = start_row.clamp(min_row, max_row);
    let r_to = end_row.clamp(min_row, max_row);
    for row in r_from..=r_to {
        let c_from = if row == r_from {
            start_col.clamp(min_col, max_col)
        } else {
            min_col
        };
        let c_to = if row == r_to {
            end_col.clamp(min_col, max_col)
        } else {
            max_col
        };
        for col in c_from..=c_to {
            if let Some(cell) = buffer.cell_mut((col, row)) {
                cell.modifier.insert(Modifier::REVERSED);
            }
        }
    }
}

pub(crate) fn extract_screen_text(buffer: &Buffer, selection: &ScreenSelection) -> Option<String> {
    if !selection.is_non_empty() {
        return None;
    }
    let area = buffer.area;
    if area.width == 0 || area.height == 0 {
        return None;
    }
    let ((start_row, start_col), (end_row, end_col)) = selection.ordered();
    let bounds = selection.bounds;
    let (region_y, region_height, region_x, region_width) =
        if bounds.width == 0 || bounds.height == 0 {
            (area.y, area.height, area.x, area.width)
        } else {
            (bounds.y, bounds.height, bounds.x, bounds.width)
        };
    let max_row = (region_y + region_height.saturating_sub(1)).min(area.y + area.height - 1);
    let max_col = (region_x + region_width.saturating_sub(1)).min(area.x + area.width - 1);
    let min_row = region_y.max(area.y);
    let min_col = region_x.max(area.x);
    let r_from = start_row.clamp(min_row, max_row);
    let r_to = end_row.clamp(min_row, max_row);
    if r_from > r_to {
        return None;
    }
    let mut rows = Vec::with_capacity((r_to - r_from + 1) as usize);
    for row in r_from..=r_to {
        let c_from = if row == r_from {
            start_col.clamp(min_col, max_col)
        } else {
            min_col
        };
        let c_to = if row == r_to {
            end_col.clamp(min_col, max_col)
        } else {
            max_col
        };
        let mut line = String::new();
        let mut skip_cols = 0usize;
        for col in c_from..=c_to {
            if skip_cols > 0 {
                skip_cols -= 1;
                continue;
            }
            if let Some(cell) = buffer.cell((col, row)) {
                let sym = cell.symbol();
                if !sym.is_empty() {
                    let w = sym.width();
                    if w > 1 {
                        skip_cols = w - 1;
                    }
                    line.push_str(sym);
                }
            }
        }
        rows.push(line.trim_end().to_owned());
    }
    let trimmed = trim_copied_edges(&rows.join("\n"));
    (!trimmed.is_empty()).then_some(trimmed)
}
