use ratatui::style::Modifier;
use ratatui::text::{Line, Span};
use unicode_segmentation::UnicodeSegmentation;

use super::drag_selection::DragSelection;
use super::rendered_line::RenderedLine;
use super::text_cells::grapheme_width;
use crate::tui_app::theme::text_strong_style;

pub(crate) fn apply_transcript_highlight(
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
