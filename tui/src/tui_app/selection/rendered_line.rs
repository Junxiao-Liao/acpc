use ratatui::text::{Line, Span};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;
use uuid::Uuid;

use super::text_cells::{extend_source_map, grapheme_width, text_width};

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
    pub is_streaming_thought: bool,
    pub tool_card_key: Option<String>,
    pub worker_session: Option<String>,
    pub board: Option<String>,
    pub research: Option<Uuid>,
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
            is_streaming_thought: false,
            tool_card_key: None,
            worker_session: None,
            board: None,
            research: None,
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
            ..Self::empty()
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
            ..Self::empty()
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
            ..Self::empty()
        }
    }

    pub(crate) fn with_copy_block(mut self, block_index: usize) -> Self {
        self.copy_block = Some(block_index);
        self
    }

    pub(crate) fn with_gutter(mut self, gutter: Span<'static>) -> Self {
        let width = gutter.content.width();
        self.line.spans.insert(0, gutter);
        self.gutter_cols += width;
        self.col_to_source_range
            .splice(0..0, std::iter::repeat_n((0, 0), width));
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

    pub(crate) fn with_streaming_thought(mut self) -> Self {
        self.is_streaming_thought = true;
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

    pub(crate) fn with_board(mut self, name: &str) -> Self {
        self.board = Some(name.to_owned());
        self
    }

    pub(crate) fn with_research(mut self, turn_id: Uuid) -> Self {
        self.research = Some(turn_id);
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

pub(crate) fn expand_line_tabs(mut line: Line<'static>) -> Line<'static> {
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
