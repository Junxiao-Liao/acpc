use ratatui::buffer::Buffer;
use ratatui::style::Modifier;
use ratatui::text::{Line, Span};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use crate::tui_app::theme::text_strong_style;

pub(crate) fn cell_width(ch: char) -> usize {
    match ch {
        '\t' => 4,
        c if c.is_control() => 0,
        c => UnicodeWidthChar::width(c).unwrap_or(0),
    }
}

#[derive(Clone, Debug)]
pub struct RenderedLine {
    pub line: Line<'static>,
    pub source: String,
    pub gutter_cols: usize,
    pub join_with_previous: Option<&'static str>,
    pub col_to_source_byte: Vec<usize>,
    pub copy_block: Option<usize>,
    pub fold_key: Option<usize>,
    pub worker_session: Option<String>,
}

impl RenderedLine {
    pub fn empty() -> Self {
        Self {
            line: Line::default(),
            source: String::new(),
            gutter_cols: 0,
            join_with_previous: None,
            col_to_source_byte: Vec::new(),
            copy_block: None,
            fold_key: None,
            worker_session: None,
        }
    }

    pub fn plain(
        line: Line<'static>,
        source: String,
        gutter_cols: usize,
        join_with_previous: Option<&'static str>,
    ) -> Self {
        let col_to_source_byte = build_linear_map(&source, gutter_cols);
        Self {
            line,
            source,
            gutter_cols,
            join_with_previous,
            col_to_source_byte,
            copy_block: None,
            fold_key: None,
            worker_session: None,
        }
    }

    pub fn mapped(
        line: Line<'static>,
        source: String,
        gutter_cols: usize,
        join_with_previous: Option<&'static str>,
        col_to_source_byte: Vec<usize>,
    ) -> Self {
        Self {
            line,
            source,
            gutter_cols,
            join_with_previous,
            col_to_source_byte,
            copy_block: None,
            fold_key: None,
            worker_session: None,
        }
    }

    pub fn with_copy_block(mut self, block_index: usize) -> Self {
        self.copy_block = Some(block_index);
        self
    }

    pub fn with_fold_key(mut self, key: usize) -> Self {
        self.fold_key = Some(key);
        self
    }

    pub fn with_worker_session(mut self, session_id: &str) -> Self {
        self.worker_session = Some(session_id.to_owned());
        self
    }

    pub fn visible_width(&self) -> usize {
        self.line
            .spans
            .iter()
            .flat_map(|span| span.content.chars())
            .map(cell_width)
            .sum()
    }

    pub fn slice_source(&self, start_col: usize, end_col: usize) -> &str {
        if self.source.is_empty() || start_col >= end_col {
            return "";
        }
        let width = self.visible_width();
        if start_col <= self.gutter_cols && end_col >= width {
            return &self.source;
        }
        let start_byte = self.byte_at_col(start_col, false);
        let end_byte = self.byte_at_col(end_col, true);
        if start_byte >= end_byte || end_byte > self.source.len() {
            return "";
        }
        &self.source[start_byte..end_byte]
    }

    fn byte_at_col(&self, col: usize, is_end: bool) -> usize {
        if self.col_to_source_byte.is_empty() {
            return if is_end { self.source.len() } else { 0 };
        }
        if col < self.gutter_cols {
            return 0;
        }
        if col >= self.col_to_source_byte.len() {
            return self.source.len();
        }
        let byte = self.col_to_source_byte[col].min(self.source.len());
        if is_end
            && col > self.gutter_cols
            && self.col_to_source_byte[col - 1] == self.col_to_source_byte[col]
        {
            return self.source[byte..]
                .chars()
                .next()
                .map(|ch| byte + ch.len_utf8())
                .unwrap_or(byte);
        }
        byte
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DragSelection {
    pub anchor_line: usize,
    pub anchor_col: usize,
    pub focus_line: usize,
    pub focus_col: usize,
    pub dragging: bool,
}

impl DragSelection {
    pub fn start(line: usize, col: usize) -> Self {
        Self {
            anchor_line: line,
            anchor_col: col,
            focus_line: line,
            focus_col: col,
            dragging: true,
        }
    }

    pub fn update(&mut self, line: usize, col: usize) {
        self.focus_line = line;
        self.focus_col = col;
    }

    pub fn finish(&mut self, line: usize, col: usize) {
        self.focus_line = line;
        self.focus_col = col;
        self.dragging = false;
    }

    pub fn is_non_empty(&self) -> bool {
        self.anchor_line != self.focus_line || self.anchor_col != self.focus_col
    }

    pub fn ordered(&self) -> ((usize, usize), (usize, usize)) {
        if (self.anchor_line, self.anchor_col) <= (self.focus_line, self.focus_col) {
            (
                (self.anchor_line, self.anchor_col),
                (self.focus_line, self.focus_col),
            )
        } else {
            (
                (self.focus_line, self.focus_col),
                (self.anchor_line, self.anchor_col),
            )
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScreenSelection {
    pub anchor_row: u16,
    pub anchor_col: u16,
    pub focus_row: u16,
    pub focus_col: u16,
    pub dragging: bool,
    pub bounds: ratatui::layout::Rect,
}

impl ScreenSelection {
    pub fn start(row: u16, col: u16, bounds: ratatui::layout::Rect) -> Self {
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

    pub fn update(&mut self, row: u16, col: u16) {
        let (row, col) = self.clamped(row, col);
        self.focus_row = row;
        self.focus_col = col;
    }

    pub fn finish(&mut self, row: u16, col: u16) {
        let (row, col) = self.clamped(row, col);
        self.focus_row = row;
        self.focus_col = col;
        self.dragging = false;
    }

    pub fn is_non_empty(&self) -> bool {
        self.anchor_row != self.focus_row || self.anchor_col != self.focus_col
    }

    pub fn ordered(&self) -> ((u16, u16), (u16, u16)) {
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

pub fn extract_markdown(lines: &[RenderedLine], selection: &DragSelection) -> Option<String> {
    if !selection.is_non_empty() || lines.is_empty() {
        return None;
    }
    let ((start_line, start_col), (end_line, end_col)) = selection.ordered();
    let last_valid = lines.len().saturating_sub(1);
    let from = start_line.min(last_valid);
    let to = end_line.min(last_valid);
    let mut output = String::new();
    let mut has_prev = false;
    for (abs_line, rendered) in lines.iter().enumerate().take(to + 1).skip(from) {
        let width = rendered.visible_width();
        let line_start = if abs_line == from { start_col } else { 0 };
        let line_end = if abs_line == to { end_col } else { width };
        let slice = rendered.slice_source(line_start, line_end);
        if has_prev {
            if let Some(join) = rendered.join_with_previous {
                output.push_str(join);
            } else {
                output.push('\n');
            }
        }
        output.push_str(slice);
        has_prev = true;
    }
    let trimmed = trim_copied_edges(&output);
    (!trimmed.is_empty()).then_some(trimmed)
}

pub fn apply_transcript_highlight(
    lines: &[RenderedLine],
    viewport_start_line: usize,
    selection: Option<&DragSelection>,
) -> Vec<Line<'static>> {
    let Some(sel) = selection.filter(|sel| sel.is_non_empty()) else {
        return lines.iter().map(|rendered| rendered.line.clone()).collect();
    };
    let ((start_line, start_col), (end_line, end_col)) = sel.ordered();
    lines
        .iter()
        .enumerate()
        .map(|(offset, rendered)| {
            let abs_line = viewport_start_line + offset;
            if abs_line < start_line || abs_line > end_line {
                return rendered.line.clone();
            }
            let width = rendered.visible_width();
            let from = if abs_line == start_line { start_col } else { 0 };
            let to = if abs_line == end_line { end_col } else { width };
            highlight_line(&rendered.line, from, to)
        })
        .collect()
}

pub fn apply_screen_highlight(buffer: &mut Buffer, selection: Option<&ScreenSelection>) {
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

pub fn extract_screen_text(buffer: &Buffer, selection: &ScreenSelection) -> Option<String> {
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

pub fn word_selection(rendered: &RenderedLine, column: usize) -> Option<(usize, usize)> {
    if column < rendered.gutter_cols {
        return None;
    }
    let text: String = rendered
        .line
        .spans
        .iter()
        .map(|span| span.content.as_ref())
        .collect();
    if text.is_empty() {
        return None;
    }
    let mut col = 0usize;
    let mut cells = Vec::new();
    for ch in text.chars() {
        let w = cell_width(ch);
        if w > 0 {
            cells.push((col, col + w, ch));
        }
        col += w;
    }
    let index = cells
        .iter()
        .position(|(start, end, _)| column >= *start && column < *end)
        .or_else(|| {
            column.checked_sub(1).and_then(|prev| {
                cells
                    .iter()
                    .position(|(start, end, _)| prev >= *start && prev < *end)
            })
        })?;
    let (_, _, ch) = cells[index];
    if !(ch.is_alphanumeric() || ch == '_' || ch == '-' || ch == '/' || ch == '.') {
        let (start, end, _) = cells[index];
        return (end > start).then_some((start, end));
    }
    let mut first = index;
    while first > 0 && is_word_char(cells[first - 1].2) {
        first -= 1;
    }
    let mut last = index;
    while last + 1 < cells.len() && is_word_char(cells[last + 1].2) {
        last += 1;
    }
    Some((cells[first].0, cells[last].1))
}

pub fn line_selection(rendered: &RenderedLine) -> Option<(usize, usize)> {
    let width = rendered.visible_width();
    (width > 0).then_some((0, width))
}

pub fn trim_copied_edges(text: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let first = lines.iter().position(|line| !line.trim().is_empty());
    let last = lines.iter().rposition(|line| !line.trim().is_empty());
    match (first, last) {
        (Some(start), Some(end)) => lines[start..=end]
            .iter()
            .map(|line| line.trim_end())
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

fn is_word_char(ch: char) -> bool {
    ch.is_alphanumeric() || matches!(ch, '_' | '-' | '/' | '.')
}

fn highlight_line(line: &Line<'static>, from: usize, to: usize) -> Line<'static> {
    if from >= to {
        return line.clone();
    }
    let selected_style = text_strong_style().add_modifier(Modifier::REVERSED);
    let mut out_spans = Vec::new();
    let mut col = 0usize;
    let mut prev_inside = false;
    for span in &line.spans {
        let mut normal_buf = String::new();
        let mut selected_buf = String::new();
        for ch in span.content.chars() {
            let cw = cell_width(ch);
            let inside = if cw == 0 {
                prev_inside
            } else {
                col + cw > from && col < to
            };
            prev_inside = inside;
            if inside {
                if !normal_buf.is_empty() {
                    out_spans.push(Span::styled(std::mem::take(&mut normal_buf), span.style));
                }
                selected_buf.push(ch);
            } else {
                if !selected_buf.is_empty() {
                    out_spans.push(Span::styled(
                        std::mem::take(&mut selected_buf),
                        selected_style,
                    ));
                }
                normal_buf.push(ch);
            }
            col += cw;
        }
        if !normal_buf.is_empty() {
            out_spans.push(Span::styled(normal_buf, span.style));
        }
        if !selected_buf.is_empty() {
            out_spans.push(Span::styled(selected_buf, selected_style));
        }
    }
    Line::from(out_spans)
}

fn build_linear_map(source: &str, gutter_cols: usize) -> Vec<usize> {
    let mut map = vec![0usize; gutter_cols];
    for (byte_index, ch) in source.char_indices() {
        let cw = cell_width(ch);
        for _ in 0..cw {
            map.push(byte_index);
        }
    }
    map
}
