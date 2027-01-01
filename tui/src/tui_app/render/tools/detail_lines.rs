use acpc_protocol::approval_content::mentions_path_or_shortened;
use ratatui::style::Style;
use ratatui::text::Span;
use rust_i18n::t;

use super::card::failed;
use super::fields::tool_status_is_active;
use super::images::ToolImage;
use crate::strings::app;
use crate::tui_app::markdown::wrap_words;
use crate::tui_app::render::transcript_blocks::{faint_style, gutter_line};
use crate::tui_app::render::truncate_width;
use crate::tui_app::selection::RenderedLine;
use crate::tui_app::state::{ChangedLine, ChangedLineKind, ToolCall, ToolDiff};
use crate::tui_app::text_sanitize::sanitize_terminal_text;
use crate::tui_app::theme::{err_color, ok_color, text_muted_style};
use crate::tui_app::transcript_folds::line_count_label;

const PREVIEW_LINES: usize = 3;
const ROWS_OF_A_PREVIEW_LINE: usize = 2;
const ERROR_WORDS: [&str; 6] = ["error", "failed", "failure", "panic", "exception", "stderr"];
const DETAIL_GUTTER: &str = "  │ ";

pub(super) enum DetailLine {
    Argument(String),
    Output(String),
    Changed(ChangedLine),
}

pub(super) fn output_lines(output: &str) -> Vec<String> {
    let mut lines: Vec<String> = sanitize_terminal_text(output)
        .lines()
        .map(str::to_owned)
        .collect();
    while lines.last().is_some_and(|line| line.trim().is_empty()) {
        lines.pop();
    }
    lines
}

pub(super) fn change_lines(diffs: &[ToolDiff], heading: &str) -> Vec<DetailLine> {
    diffs
        .iter()
        .flat_map(|diff| {
            let is_named = diffs.len() == 1 && mentions_path_or_shortened(heading, &diff.path);
            let starts_with_file = diff
                .lines
                .first()
                .is_some_and(|line| line.kind == ChangedLineKind::File);
            let name = (!is_named && !starts_with_file && !diff.path.is_empty()).then(|| {
                DetailLine::Changed(ChangedLine {
                    kind: ChangedLineKind::File,
                    text: diff.path.clone(),
                })
            });
            name.into_iter()
                .chain(diff.lines.iter().cloned().map(DetailLine::Changed))
        })
        .collect()
}

pub(super) fn image_rows(images: &[ToolImage], width: usize) -> Vec<RenderedLine> {
    images
        .iter()
        .map(|image| {
            let size = image.width.zip(image.height);
            [
                Some(image.mime_type.clone()),
                size.map(|(width, height)| format!("{width}×{height}")),
                Some(image.path.display().to_string()),
            ]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" · ")
        })
        .flat_map(|text| wrapped(&DetailLine::Output(text), width))
        .collect()
}

pub(super) fn wrapped(line: &DetailLine, width: usize) -> Vec<RenderedLine> {
    let (text, style) = match line {
        DetailLine::Argument(text) => (text.clone(), faint_style()),
        DetailLine::Output(text) => (text.clone(), text_muted_style()),
        DetailLine::Changed(line) => changed_line_text(line),
    };
    wrap_words(&text, width)
        .into_iter()
        .map(|row| {
            let text = Span::styled(row.text, style);
            gutter_line(DETAIL_GUTTER, text, row.join_with_previous)
        })
        .collect()
}

fn changed_line_text(line: &ChangedLine) -> (String, Style) {
    let text = &line.text;
    match line.kind {
        ChangedLineKind::Added => (format!("+ {text}"), Style::default().fg(ok_color())),
        ChangedLineKind::Removed => (format!("- {text}"), Style::default().fg(err_color())),
        ChangedLineKind::Context => (format!("  {text}"), text_muted_style()),
        ChangedLineKind::Hunk | ChangedLineKind::File => (text.clone(), faint_style()),
        ChangedLineKind::Unchanged(count) => {
            let lines = line_count_label(count);
            let label = t!(app::TOOL_UNCHANGED_LINES, lines = lines).into_owned();
            (label, faint_style())
        }
    }
}

pub(super) struct PreviewLine<'a>(&'a str);

impl PreviewLine<'_> {
    pub(super) fn rows(&self, width: usize) -> Vec<RenderedLine> {
        let rows = wrap_words(self.0, width);
        let is_cut = rows.len() > ROWS_OF_A_PREVIEW_LINE;
        rows.into_iter()
            .take(ROWS_OF_A_PREVIEW_LINE)
            .enumerate()
            .map(|(index, row)| {
                let text = if is_cut && index + 1 == ROWS_OF_A_PREVIEW_LINE {
                    truncate_width(&format!("{}…", row.text.trim_end()), width)
                } else {
                    row.text
                };
                let text = Span::styled(text, text_muted_style());
                gutter_line(DETAIL_GUTTER, text, row.join_with_previous)
            })
            .collect()
    }
}

pub(super) struct Preview<'a> {
    pub lines: Vec<PreviewLine<'a>>,
    pub hidden_after: Option<usize>,
}

pub(super) fn preview<'a>(call: &ToolCall, output: &'a [String]) -> Preview<'a> {
    let last_start = output.len().saturating_sub(PREVIEW_LINES);
    let start = if failed(call) {
        output
            .iter()
            .position(|line| names_an_error(line))
            .map_or(last_start, |first| first.min(last_start))
    } else if tool_status_is_active(&call.status) {
        last_start
    } else {
        output.len()
    };
    let lines: Vec<_> = output
        .iter()
        .skip(start)
        .take(PREVIEW_LINES)
        .map(|line| PreviewLine(line))
        .collect();
    let hidden = output.len() - lines.len();
    Preview {
        hidden_after: (failed(call) && hidden > 0).then_some(hidden),
        lines,
    }
}

fn names_an_error(line: &str) -> bool {
    let line = line.to_ascii_lowercase();
    ERROR_WORDS.iter().any(|word| line.contains(word))
}
