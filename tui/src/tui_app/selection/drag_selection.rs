use unicode_segmentation::UnicodeSegmentation;

use super::rendered_line::RenderedLine;
use super::text_cells::grapheme_width;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct DragSelection {
    pub anchor_line: usize,
    pub anchor_col: usize,
    pub focus_line: usize,
    pub focus_col: usize,
    pub dragging: bool,
}

impl DragSelection {
    pub(crate) fn start(line: usize, col: usize) -> Self {
        Self {
            anchor_line: line,
            anchor_col: col,
            focus_line: line,
            focus_col: col,
            dragging: true,
        }
    }

    pub(crate) fn update(&mut self, line: usize, col: usize) {
        self.focus_line = line;
        self.focus_col = col;
    }

    pub(crate) fn finish(&mut self, line: usize, col: usize) {
        self.focus_line = line;
        self.focus_col = col;
        self.dragging = false;
    }

    pub(crate) fn is_non_empty(&self) -> bool {
        self.anchor_line != self.focus_line || self.anchor_col != self.focus_col
    }

    pub(crate) fn ordered(&self) -> ((usize, usize), (usize, usize)) {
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

pub(crate) fn extract_markdown(
    lines: &[RenderedLine],
    selection: &DragSelection,
) -> Option<String> {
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

pub(crate) fn word_selection(rendered: &RenderedLine, column: usize) -> Option<(usize, usize)> {
    if column < rendered.gutter_cols {
        return None;
    }
    let mut col = 0;
    let mut cells = Vec::new();
    for span in &rendered.line.spans {
        for grapheme in span.content.graphemes(true) {
            let width = grapheme_width(grapheme);
            if width > 0
                && let Some(ch) = grapheme.chars().next()
            {
                cells.push((col, col + width, ch));
            }
            col += width;
        }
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
    let &(start, end, ch) = cells.get(index)?;
    if !is_word_char(ch) {
        return (end > start).then_some((start, end));
    }
    let word_start = cells
        .iter()
        .take(index)
        .rev()
        .take_while(|(_, _, ch)| is_word_char(*ch))
        .last()
        .map_or(start, |(start, _, _)| *start);
    let word_end = cells
        .iter()
        .skip(index + 1)
        .take_while(|(_, _, ch)| is_word_char(*ch))
        .last()
        .map_or(end, |(_, end, _)| *end);
    Some((word_start, word_end))
}

pub(crate) fn line_selection(rendered: &RenderedLine) -> Option<(usize, usize)> {
    (rendered.visible_width() > 0).then_some((0, rendered.visible_width()))
}

pub(crate) fn trim_copied_edges(text: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let nonempty = |line: &&str| !line.trim().is_empty();
    match (
        lines.iter().position(nonempty),
        lines.iter().rposition(nonempty),
    ) {
        (Some(start), Some(end)) => lines
            .iter()
            .take(end + 1)
            .skip(start)
            .map(|line| line.trim_end())
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

fn is_word_char(ch: char) -> bool {
    ch.is_alphanumeric() || matches!(ch, '_' | '-' | '/' | '.')
}
