use ratatui::buffer::Buffer;
use ratatui::layout::Rect;

use unicode_width::UnicodeWidthStr;

pub(crate) fn drawn_rows(buffer: &Buffer, area: Rect) -> Vec<Rect> {
    let area = area.intersection(buffer.area);
    (area.top()..area.bottom())
        .filter_map(|row| drawn_row(buffer, area, row))
        .collect()
}

fn drawn_row(buffer: &Buffer, area: Rect, row: u16) -> Option<Rect> {
    let mut drawn = (area.left()..area.right()).filter_map(|column| {
        let symbol = buffer.cell((column, row))?.symbol();
        let width = u16::try_from(symbol.width()).unwrap_or(1).max(1);
        (!symbol.trim().is_empty()).then(|| (column, column.saturating_add(width)))
    });
    let (start, first_end) = drawn.next()?;
    let end = drawn.next_back().map_or(first_end, |(_, end)| end);
    Some(Rect::new(start, row, end.min(area.right()) - start, 1))
}
