use ratatui::style::Modifier;
use ratatui::text::{Line, Span};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use crate::tui_app::theme::text_strong_style;

pub(crate) fn cell_width(ch: char) -> usize {
    match ch {
        '\t' => 4,
        c if c.is_control() => 0,
        c => UnicodeWidthChar::width(c).unwrap_or(0),
    }
}

pub(crate) fn grapheme_width(grapheme: &str) -> usize {
    if grapheme == "\t" {
        4
    } else if grapheme.contains(char::is_control) {
        0
    } else {
        UnicodeWidthStr::width(grapheme)
    }
}

pub(crate) fn text_width(text: &str) -> usize {
    text.graphemes(true).map(grapheme_width).sum()
}

pub(crate) fn extend_source_map(map: &mut Vec<(usize, usize)>, text: &str, source_offset: usize) {
    let mut last_width = 0;
    for (offset, grapheme) in text.grapheme_indices(true) {
        let start = source_offset + offset;
        let end = start + grapheme.len();
        let width = grapheme_width(grapheme);
        if width == 0 {
            let start_index = map.len() - last_width;
            for (_, end_byte) in &mut map[start_index..] {
                *end_byte = end;
            }
        } else {
            map.extend(std::iter::repeat_n((start, end), width));
            last_width = width;
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct RenderedLine {
    pub line: Line<'static>,
    pub source: String,
    pub gutter_cols: usize,
    pub join_with_previous: Option<&'static str>,
    pub col_to_source_range: Vec<(usize, usize)>,
    pub copy_block: Option<usize>,
    pub copyable: bool,
    pub fold_key: Option<usize>,
    pub streaming_thought_key: Option<String>,
    pub tool_card_key: Option<String>,
    pub worker_session: Option<String>,
}

impl RenderedLine {
    pub(crate) fn empty() -> Self {
        Self {
            line: Line::default(),
            source: String::new(),
            gutter_cols: 0,
            join_with_previous: None,
            col_to_source_range: Vec::new(),
            copy_block: None,
            copyable: true,
            fold_key: None,
            streaming_thought_key: None,
            tool_card_key: None,
            worker_session: None,
        }
    }

    pub(crate) fn plain(
        line: Line<'static>,
        source: String,
        gutter_cols: usize,
        join_with_previous: Option<&'static str>,
    ) -> Self {
        let line = expand_line_tabs(line);
        let source = if source.is_empty() && line_visible_width(&line) > gutter_cols {
            rendered_source_after_gutter(&line, gutter_cols)
        } else {
            source
        };
        let col_to_source_range = build_linear_map(&source, gutter_cols);
        Self {
            line,
            source,
            gutter_cols,
            join_with_previous,
            col_to_source_range,
            copy_block: None,
            copyable: true,
            fold_key: None,
            streaming_thought_key: None,
            tool_card_key: None,
            worker_session: None,
        }
    }

    pub(crate) fn from_styled_spans(
        gutter_cols: usize,
        spans: Vec<Span<'static>>,
        join_with_previous: Option<&'static str>,
    ) -> Self {
        let line = expand_line_tabs(Line::from(spans));
        let source = rendered_source_after_gutter(&line, gutter_cols);
        let col_to_source_range = build_linear_map(&source, gutter_cols);
        Self {
            line,
            source,
            gutter_cols,
            join_with_previous,
            col_to_source_range,
            copy_block: None,
            copyable: true,
            fold_key: None,
            streaming_thought_key: None,
            tool_card_key: None,
            worker_session: None,
        }
    }

    pub(crate) fn mapped(
        line: Line<'static>,
        source: String,
        gutter_cols: usize,
        join_with_previous: Option<&'static str>,
        col_to_source_range: Vec<(usize, usize)>,
    ) -> Self {
        Self {
            line: expand_line_tabs(line),
            source,
            gutter_cols,
            join_with_previous,
            col_to_source_range,
            copy_block: None,
            copyable: true,
            fold_key: None,
            streaming_thought_key: None,
            tool_card_key: None,
            worker_session: None,
        }
    }

    pub(crate) fn with_copy_block(mut self, block_index: usize) -> Self {
        self.copy_block = Some(block_index);
        self
    }

    pub(crate) fn non_copyable(mut self) -> Self {
        self.copyable = false;
        self.source.clear();
        self.col_to_source_range.clear();
        self
    }

    pub(crate) fn with_fold_key(mut self, key: usize) -> Self {
        self.fold_key = Some(key);
        self
    }

    pub(crate) fn with_streaming_thought_key(mut self, key: &str) -> Self {
        self.streaming_thought_key = Some(key.to_owned());
        self
    }

    pub(crate) fn with_tool_card_key(mut self, key: &str) -> Self {
        self.tool_card_key = Some(key.to_owned());
        self
    }

    pub(crate) fn with_worker_session(mut self, session_id: &str) -> Self {
        self.worker_session = Some(session_id.to_owned());
        self
    }

    pub(crate) fn visible_width(&self) -> usize {
        self.line
            .spans
            .iter()
            .map(|span| text_width(&span.content))
            .sum()
    }

    pub(crate) fn slice_source(&self, start_col: usize, end_col: usize) -> &str {
        if !self.copyable || self.source.is_empty() || start_col >= end_col {
            return "";
        }
        let width = self.visible_width();
        if start_col < self.gutter_cols && end_col >= width {
            return &self.source;
        }
        let start_byte = self.range_start_at(start_col);
        let end_byte = self.range_end_at(end_col.saturating_sub(1));
        if start_byte >= end_byte || end_byte > self.source.len() {
            return "";
        }
        &self.source[start_byte..end_byte]
    }

    fn range_start_at(&self, col: usize) -> usize {
        if self.col_to_source_range.is_empty() {
            return 0;
        }
        if col < self.gutter_cols {
            return 0;
        }
        let Some(&(start, _)) = self.col_to_source_range.get(col) else {
            return self.source.len();
        };
        start.min(self.source.len())
    }

    fn range_end_at(&self, col: usize) -> usize {
        if self.col_to_source_range.is_empty() {
            return self.source.len();
        }
        if col < self.gutter_cols {
            return 0;
        }
        let Some(&(_, end)) = self.col_to_source_range.get(col) else {
            return self.source.len();
        };
        end.min(self.source.len())
    }
}

fn line_visible_width(line: &Line<'static>) -> usize {
    line.spans
        .iter()
        .map(|span| text_width(&span.content))
        .sum()
}

fn rendered_source_after_gutter(line: &Line<'static>, gutter_cols: usize) -> String {
    if gutter_cols == 0 {
        return line
            .spans
            .iter()
            .map(|span| span.content.as_ref())
            .collect();
    }
    let rendered: String = line
        .spans
        .iter()
        .map(|span| span.content.as_ref())
        .collect();
    let mut width = 0usize;
    let mut start_byte = rendered.len();
    for (index, grapheme) in rendered.grapheme_indices(true) {
        if width >= gutter_cols {
            start_byte = index;
            break;
        }
        width += grapheme_width(grapheme);
        start_byte = index + grapheme.len();
    }
    if width < gutter_cols {
        return String::new();
    }
    rendered[start_byte..].to_owned()
}

fn expand_line_tabs(mut line: Line<'static>) -> Line<'static> {
    if !line.spans.iter().any(|span| span.content.contains('\t')) {
        return line;
    }
    for span in &mut line.spans {
        if span.content.contains('\t') {
            let expanded = span.content.replace('\t', "    ");
            span.content = expanded.into();
        }
    }
    line
}

fn build_linear_map(source: &str, gutter_cols: usize) -> Vec<(usize, usize)> {
    let mut map = vec![(0, 0); gutter_cols];
    extend_source_map(&mut map, source, 0);
    map
}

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

pub(super) fn extract_markdown(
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

pub(super) fn apply_transcript_highlight(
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

pub(super) fn word_selection(rendered: &RenderedLine, column: usize) -> Option<(usize, usize)> {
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

pub(super) fn line_selection(rendered: &RenderedLine) -> Option<(usize, usize)> {
    (rendered.visible_width() > 0).then_some((0, rendered.visible_width()))
}

pub(super) fn trim_copied_edges(text: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let nonempty = |line: &&str| !line.trim().is_empty();
    match (
        lines.iter().position(nonempty),
        lines.iter().rposition(nonempty),
    ) {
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
        for grapheme in span.content.graphemes(true) {
            let cw = grapheme_width(grapheme);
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
                selected_buf.push_str(grapheme);
            } else {
                if !selected_buf.is_empty() {
                    out_spans.push(Span::styled(
                        std::mem::take(&mut selected_buf),
                        selected_style,
                    ));
                }
                normal_buf.push_str(grapheme);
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
