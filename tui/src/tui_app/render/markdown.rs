use pulldown_cmark::{Event, OffsetIter, Options, Parser};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use unicode_segmentation::UnicodeSegmentation;

use rust_i18n::t;

use crate::strings::app;
use crate::tui_app::markdown_inline::{InlineAtom, atom_spans, wrap_atoms};
use crate::tui_app::markdown_parse::{MarkdownBlock, parse_blocks, plain_style};
use crate::tui_app::markdown_table::render_table;
use crate::tui_app::selection::{RenderedLine, extend_source_map, grapheme_width, text_width};
use crate::tui_app::text_sanitize::sanitize_terminal_text;
use crate::tui_app::theme::{
    accent_style, border_color, code_color, surface_bg, text_faint_color, text_muted_style,
    tool_color,
};

pub(crate) struct RenderedMarkdown {
    pub lines: Vec<RenderedLine>,
    pub code_blocks: Vec<String>,
}

const CODE_CORNER_WIDTH: usize = 3;

struct MarkdownOutput {
    lines: Vec<RenderedLine>,
    code_blocks: Vec<String>,
}

fn markdown_events(text: &str) -> OffsetIter<'_> {
    let options =
        Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    Parser::new_ext(text, options).into_offset_iter()
}

pub(crate) fn finished_markdown_len(text: &str) -> usize {
    if sanitize_terminal_text(text) != text {
        return 0;
    }
    let block_starts = markdown_events(text).scan(0usize, |depth, (event, range)| {
        let starts_block = *depth == 0;
        match event {
            Event::Start(_) => *depth += 1,
            Event::End(_) => *depth = depth.saturating_sub(1),
            _ => {}
        }
        Some(starts_block.then_some(range.start))
    });
    let (blocks, last_start) = block_starts
        .flatten()
        .fold((0usize, 0usize), |(blocks, _), start| (blocks + 1, start));
    if blocks < 2 {
        return 0;
    }
    text.get(..last_start)
        .and_then(|before| before.rfind('\n'))
        .map_or(0, |line_end| line_end + 1)
}

pub(crate) fn render_markdown_wrapped(text: &str, max_width: usize) -> RenderedMarkdown {
    let clean = sanitize_terminal_text(text);
    let width = max_width.max(12);
    let mut events = markdown_events(&clean).peekable();
    let blocks = parse_blocks(&mut events, plain_style());
    let mut output = MarkdownOutput {
        lines: Vec::new(),
        code_blocks: Vec::new(),
    };
    render_blocks(&blocks, "  ", width, &mut output, true);
    if output.lines.is_empty() {
        output.lines.push(RenderedLine::empty());
    }
    RenderedMarkdown {
        lines: output.lines,
        code_blocks: output.code_blocks,
    }
}

fn render_blocks(
    blocks: &[MarkdownBlock],
    prefix: &str,
    width: usize,
    output: &mut MarkdownOutput,
    spaced: bool,
) {
    for (index, block) in blocks.iter().enumerate() {
        if spaced && index > 0 {
            output.lines.push(RenderedLine::empty());
        }
        render_block(block, prefix, prefix, width, output);
    }
}

fn render_block(
    block: &MarkdownBlock,
    first_prefix: &str,
    cont_prefix: &str,
    width: usize,
    output: &mut MarkdownOutput,
) {
    match block {
        MarkdownBlock::Paragraph(atoms) | MarkdownBlock::Heading(atoms) => {
            push_wrapped_atoms(&mut output.lines, first_prefix, cont_prefix, atoms, width);
        }
        MarkdownBlock::CodeBlock { language, text } => {
            render_code_block(output, width, language, text);
        }
        MarkdownBlock::Quote(blocks) => {
            let quoted = format!("{cont_prefix}│ ");
            render_blocks(blocks, &quoted, width, output, true);
        }
        MarkdownBlock::List { start, items } => {
            render_list(*start, items, cont_prefix, width, output);
        }
        MarkdownBlock::Table(table) => {
            output.lines.extend(render_table(table, width));
        }
        MarkdownBlock::Rule => render_rule(&mut output.lines, width),
        MarkdownBlock::Html(text) => {
            render_html_text(output, first_prefix, cont_prefix, width, text);
        }
    }
}

fn render_list(
    start: Option<u64>,
    items: &[Vec<MarkdownBlock>],
    prefix: &str,
    width: usize,
    output: &mut MarkdownOutput,
) {
    for (index, item) in items.iter().enumerate() {
        let marker = if let Some(first) = start {
            format!("{}.", first + index as u64)
        } else {
            "•".to_owned()
        };
        let first_prefix = format!("{prefix}{marker} ");
        let cont_prefix = format!("{prefix}{}", " ".repeat(text_width(&marker) + 1));
        render_list_item(item, &first_prefix, &cont_prefix, width, output);
    }
}

fn render_list_item(
    blocks: &[MarkdownBlock],
    first_prefix: &str,
    cont_prefix: &str,
    width: usize,
    output: &mut MarkdownOutput,
) {
    for (index, block) in blocks.iter().enumerate() {
        let first = if index == 0 {
            first_prefix
        } else {
            cont_prefix
        };
        render_block(block, first, cont_prefix, width, output);
    }
}

fn render_html_text(
    output: &mut MarkdownOutput,
    first_prefix: &str,
    cont_prefix: &str,
    width: usize,
    text: &str,
) {
    for line in text.lines() {
        let atoms = InlineAtom::new(line, plain_style());
        push_wrapped_atoms(&mut output.lines, first_prefix, cont_prefix, &atoms, width);
    }
}

fn render_rule(lines: &mut Vec<RenderedLine>, width: usize) {
    let bar = "─".repeat(width.saturating_sub(4).min(48));
    lines.push(
        RenderedLine::plain(
            Line::from(Span::styled(
                format!("  {bar}"),
                Style::default().fg(text_faint_color()),
            )),
            String::new(),
            2,
            None,
        )
        .non_copyable(),
    );
}

fn render_code_block(output: &mut MarkdownOutput, width: usize, language: &str, text: &str) {
    let block_index = output.code_blocks.len();
    let first_line = output.lines.len();
    output.code_blocks.push(text.to_owned());
    push_code_header(&mut output.lines, language, block_index);
    for raw in text.lines() {
        push_code_line(&mut output.lines, width, raw);
    }
    let widest = output
        .lines
        .iter()
        .skip(first_line)
        .map(|line| line.line.width())
        .max()
        .unwrap_or_default();
    push_code_footer(&mut output.lines, widest);
}

fn push_code_header(lines: &mut Vec<RenderedLine>, language: &str, block_index: usize) {
    let label = if language.is_empty() {
        t!(app::CODE_FALLBACK).into_owned()
    } else {
        language.to_owned()
    };
    lines.push(
        RenderedLine::plain(
            Line::from(vec![
                Span::styled("  ╭─ ", Style::default().fg(border_color())),
                Span::styled(
                    format!("{label} "),
                    text_muted_style().add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    t!(app::COPY_BUTTON),
                    Style::default()
                        .fg(tool_color())
                        .bg(surface_bg())
                        .add_modifier(Modifier::BOLD),
                ),
            ]),
            String::new(),
            2,
            None,
        )
        .with_copy_block(block_index)
        .non_copyable(),
    );
}

fn push_code_line(lines: &mut Vec<RenderedLine>, width: usize, raw: &str) {
    let chunks = wrap_source_plain(raw, width.saturating_sub(4).max(8));
    for (index, chunk) in chunks.into_iter().enumerate() {
        let gutter = if index == 0 { "  │ " } else { "  ╎ " };
        let line = Line::from(vec![
            Span::styled(gutter, Style::default().fg(border_color())),
            Span::styled(chunk.clone(), Style::default().fg(code_color())),
        ]);
        lines.push(RenderedLine::plain(
            line,
            chunk,
            4,
            (index > 0).then_some(""),
        ));
    }
}

fn push_code_footer(lines: &mut Vec<RenderedLine>, width: usize) {
    let rule_width = width.saturating_sub(CODE_CORNER_WIDTH);
    lines.push(
        RenderedLine::plain(
            Line::from(Span::styled(
                format!("  ╰{}", "─".repeat(rule_width)),
                Style::default().fg(border_color()),
            )),
            String::new(),
            2,
            None,
        )
        .non_copyable(),
    );
}

fn push_wrapped_atoms(
    out: &mut Vec<RenderedLine>,
    first_prefix: &str,
    cont_prefix: &str,
    atoms: &[InlineAtom],
    max_width: usize,
) {
    let prefix_w = text_width(first_prefix);
    let body_w = max_width.saturating_sub(prefix_w).max(8);
    let rows = wrap_atoms(atoms, body_w);
    if rows.is_empty() {
        let prefix_cols = text_width(first_prefix);
        let prefix_style = Style::default().fg(text_faint_color());
        out.push(RenderedLine::plain(
            Line::from(vec![Span::styled(first_prefix.to_owned(), prefix_style)]),
            String::new(),
            prefix_cols,
            None,
        ));
        return;
    }
    for (index, (row, join)) in rows.into_iter().enumerate() {
        let prefix = if index == 0 {
            first_prefix
        } else {
            cont_prefix
        };
        let prefix_cols = text_width(prefix);
        let prefix_style = if prefix.contains('•') {
            accent_style()
        } else {
            Style::default().fg(text_faint_color())
        };
        let mut spans = vec![Span::styled(prefix.to_owned(), prefix_style)];
        let source_text = row
            .iter()
            .map(|atom| atom.text.as_str())
            .collect::<String>();
        let mut col_to_source_range = vec![(0usize, 0usize); prefix_cols];
        extend_source_map(&mut col_to_source_range, &source_text, 0);
        spans.extend(atom_spans(&row));
        if spans.len() == 1 {
            spans.push(Span::raw(""));
        }
        out.push(RenderedLine::mapped(
            Line::from(spans),
            source_text,
            prefix_cols,
            join,
            col_to_source_range,
        ));
    }
}

fn wrap_source_plain(text: &str, max_width: usize) -> Vec<String> {
    if text.is_empty() {
        return vec![String::new()];
    }
    let mut rows = Vec::new();
    let mut current = String::new();
    let mut used = 0usize;
    for grapheme in text.graphemes(true) {
        let width = grapheme_width(grapheme);
        if !current.is_empty() && used + width > max_width {
            rows.push(std::mem::take(&mut current));
            used = 0;
        }
        current.push_str(grapheme);
        used += width;
    }
    rows.push(current);
    rows
}

#[derive(Default)]
pub(crate) struct WrappedRow {
    pub text: String,
    pub join_with_previous: Option<&'static str>,
}

pub(crate) fn wrap_words(text: &str, max_width: usize) -> Vec<WrappedRow> {
    let mut rows: Vec<WrappedRow> = Vec::new();
    for word_with_space in text.split_inclusive(' ') {
        let word = word_with_space.trim_end();
        let fits = rows
            .last()
            .is_some_and(|row| text_width(&row.text) + text_width(word) <= max_width);
        if !fits {
            let space_before = (!rows.is_empty()).then_some(" ");
            rows.extend(
                wrap_source_plain(word, max_width)
                    .into_iter()
                    .enumerate()
                    .map(|(index, chunk)| WrappedRow {
                        text: chunk,
                        join_with_previous: if index == 0 { space_before } else { Some("") },
                    }),
            );
        }
        if let Some(row) = rows.last_mut() {
            row.text.push_str(if fits {
                word_with_space
            } else {
                word_with_space.strip_prefix(word).unwrap_or_default()
            });
        }
    }
    for row in &mut rows {
        row.text.truncate(row.text.trim_end().len());
    }
    if rows.is_empty() {
        rows.push(WrappedRow::default());
    }
    rows
}

pub(crate) fn wrap_text(text: &str, max_width: usize) -> Vec<String> {
    text.lines()
        .flat_map(|line| wrap_words(line, max_width))
        .map(|row| row.text)
        .collect()
}

const SEGMENT_SEPARATOR: &str = " · ";

pub(crate) fn wrap_name(name: &str, width: usize) -> Vec<String> {
    wrap_segments(name.split(SEGMENT_SEPARATOR), width)
}

pub(crate) fn wrap_segments<'a>(
    segments: impl IntoIterator<Item = &'a str>,
    width: usize,
) -> Vec<String> {
    let width = width.max(8);
    let mut rows: Vec<String> = Vec::new();
    for segment in segments
        .into_iter()
        .map(str::trim)
        .filter(|segment| !segment.is_empty())
    {
        if let Some(row) = rows.last_mut()
            && text_width(row) + text_width(SEGMENT_SEPARATOR) + text_width(segment) <= width
        {
            row.push_str(SEGMENT_SEPARATOR);
            row.push_str(segment);
            continue;
        }
        let mut segment_rows: Vec<String> = Vec::new();
        for piece in wrap_long_part(segment, width) {
            match segment_rows.last_mut() {
                Some(row) if text_width(row) + text_width(piece.trim_end()) <= width => {
                    row.push_str(&piece);
                }
                _ => segment_rows.push(piece),
            }
        }
        rows.extend(
            segment_rows
                .into_iter()
                .map(|row| row.trim_end().to_owned()),
        );
    }
    rows
}

fn wrap_long_part(part: &str, width: usize) -> Vec<String> {
    if text_width(part.trim_end()) <= width {
        return vec![part.to_owned()];
    }
    part.split_inclusive(['/', '-', '_', ' '])
        .flat_map(|piece| wrap_source_plain(piece, width))
        .collect()
}
