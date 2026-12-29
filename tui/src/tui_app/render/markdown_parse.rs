use std::iter::Peekable;

use pulldown_cmark::{Alignment, CodeBlockKind, Event, HeadingLevel, OffsetIter, Tag, TagEnd};
use ratatui::style::{Modifier, Style};

use crate::tui_app::markdown_inline::InlineAtom;
use crate::tui_app::markdown_table::MarkdownTable;
use crate::tui_app::theme::{
    code_color, notice_style, surface_bg, text_color, text_strong_color, title_style,
    tool_color,
};

pub(crate) enum MarkdownBlock {
    Paragraph(Vec<InlineAtom>),
    Heading(Vec<InlineAtom>),
    CodeBlock {
        language: String,
        text: String,
    },
    Quote(Vec<MarkdownBlock>),
    List {
        start: Option<u64>,
        items: Vec<Vec<MarkdownBlock>>,
    },
    Table(MarkdownTable),
    Rule,
    Html(String),
}

type MarkdownEvents<'a> = Peekable<OffsetIter<'a>>;

pub(crate) fn plain_style() -> Style {
    Style::default().fg(text_color())
}

fn quote_style() -> Style {
    notice_style()
}

pub(crate) fn parse_blocks(events: &mut MarkdownEvents<'_>, base: Style) -> Vec<MarkdownBlock> {
    let mut blocks = Vec::new();
    while let Some((event, _)) = events.next() {
        match event {
            Event::Start(Tag::Paragraph) => {
                blocks.push(MarkdownBlock::Paragraph(parse_inline_until(
                    events,
                    TagEnd::Paragraph,
                    base,
                )));
            }
            Event::Start(Tag::Heading { level, .. }) => {
                blocks.push(MarkdownBlock::Heading(parse_inline_until(
                    events,
                    TagEnd::Heading(level),
                    heading_style(level),
                )));
            }
            Event::Start(Tag::CodeBlock(kind)) => {
                blocks.push(parse_code_block(events, kind));
            }
            Event::Start(Tag::BlockQuote(_)) => {
                blocks.push(MarkdownBlock::Quote(parse_blocks(events, quote_style())));
            }
            Event::Start(Tag::List(start)) => {
                blocks.push(parse_list(events, start, base));
            }
            Event::Start(Tag::Table(alignments)) => {
                blocks.push(parse_table(events, alignments));
            }
            Event::Start(Tag::HtmlBlock) => {
                blocks.push(MarkdownBlock::Html(parse_text_block(
                    events,
                    TagEnd::HtmlBlock,
                )));
            }
            Event::Rule => blocks.push(MarkdownBlock::Rule),
            Event::End(_) => break,
            event if is_inline_event(&event) => {
                let mut inline = InlineBuilder::new(base);
                inline.handle(event);
                collect_inline(events, &mut inline);
                let atoms = inline.finish();
                if !atoms.is_empty() {
                    blocks.push(MarkdownBlock::Paragraph(atoms));
                }
            }
            _ => {}
        }
    }
    blocks
}

fn heading_style(level: HeadingLevel) -> Style {
    match level {
        HeadingLevel::H1 => title_style().add_modifier(Modifier::UNDERLINED),
        _ => title_style(),
    }
}

fn strong_style(current: Style) -> Style {
    let style = if current.fg.is_none() || current.fg == Some(text_color()) {
        current.fg(text_strong_color())
    } else {
        current
    };
    style.add_modifier(Modifier::BOLD)
}

fn parse_list(events: &mut MarkdownEvents<'_>, start: Option<u64>, base: Style) -> MarkdownBlock {
    let mut items = Vec::new();
    while let Some((event, _)) = events.next() {
        match event {
            Event::Start(Tag::Item) => items.push(parse_blocks(events, base)),
            Event::End(TagEnd::List(_)) => break,
            _ => {}
        }
    }
    MarkdownBlock::List { start, items }
}

fn parse_table(events: &mut MarkdownEvents<'_>, alignments: Vec<Alignment>) -> MarkdownBlock {
    let mut rows = Vec::new();
    while let Some((event, _)) = events.next() {
        match event {
            Event::Start(Tag::TableHead) => {
                rows.push(parse_table_cells(events, TagEnd::TableHead, true));
            }
            Event::Start(Tag::TableRow) => {
                rows.push(parse_table_cells(events, TagEnd::TableRow, false));
            }
            Event::End(TagEnd::Table) => break,
            _ => {}
        }
    }
    MarkdownBlock::Table(MarkdownTable { alignments, rows })
}

fn parse_table_cells(
    events: &mut MarkdownEvents<'_>,
    row_end: TagEnd,
    header: bool,
) -> Vec<Vec<InlineAtom>> {
    let mut cells = Vec::new();
    let base = if header {
        title_style()
    } else {
        plain_style()
    };
    while let Some((event, _)) = events.next() {
        match event {
            Event::Start(Tag::TableCell) => {
                cells.push(parse_inline_until(events, TagEnd::TableCell, base));
            }
            Event::End(tag) if tag == row_end => break,
            _ => {}
        }
    }
    cells
}

fn parse_code_block(events: &mut MarkdownEvents<'_>, kind: CodeBlockKind<'_>) -> MarkdownBlock {
    let language = match kind {
        CodeBlockKind::Fenced(language) => language.into_string(),
        CodeBlockKind::Indented => String::new(),
    };
    let mut text = parse_text_block(events, TagEnd::CodeBlock);
    if text.ends_with('\n') {
        text.pop();
    }
    MarkdownBlock::CodeBlock { language, text }
}

fn parse_text_block(events: &mut MarkdownEvents<'_>, end: TagEnd) -> String {
    let mut text = String::new();
    for (event, _) in events.by_ref() {
        match event {
            Event::Text(part) | Event::Html(part) => text.push_str(&part),
            Event::End(tag) if tag == end => break,
            _ => {}
        }
    }
    text
}

fn parse_inline_until(
    events: &mut MarkdownEvents<'_>,
    end: TagEnd,
    base: Style,
) -> Vec<InlineAtom> {
    let mut inline = InlineBuilder::new(base);
    for (event, _) in events.by_ref() {
        let reached_end = matches!(&event, Event::End(tag) if *tag == end);
        if reached_end {
            break;
        }
        inline.handle(event);
    }
    inline.finish()
}

fn collect_inline(events: &mut MarkdownEvents<'_>, inline: &mut InlineBuilder) {
    while events
        .peek()
        .is_some_and(|(event, _)| is_inline_event(event))
    {
        let Some((event, _)) = events.next() else {
            break;
        };
        inline.handle(event);
    }
}

fn is_inline_event(event: &Event<'_>) -> bool {
    matches!(
        event,
        Event::Text(_)
            | Event::Code(_)
            | Event::InlineMath(_)
            | Event::DisplayMath(_)
            | Event::InlineHtml(_)
            | Event::FootnoteReference(_)
            | Event::SoftBreak
            | Event::HardBreak
            | Event::TaskListMarker(_)
    ) || matches!(
        event,
        Event::Start(
            Tag::Emphasis
                | Tag::Strong
                | Tag::Strikethrough
                | Tag::Superscript
                | Tag::Subscript
                | Tag::Link { .. }
                | Tag::Image { .. }
        )
    ) || matches!(
        event,
        Event::End(
            TagEnd::Emphasis
                | TagEnd::Strong
                | TagEnd::Strikethrough
                | TagEnd::Superscript
                | TagEnd::Subscript
                | TagEnd::Link
                | TagEnd::Image
        )
    )
}

struct InlineBuilder {
    atoms: Vec<InlineAtom>,
    styles: Vec<Style>,
}

impl InlineBuilder {
    fn new(base: Style) -> Self {
        Self {
            atoms: Vec::new(),
            styles: vec![base],
        }
    }

    fn finish(self) -> Vec<InlineAtom> {
        self.atoms
    }

    fn current_style(&self) -> Style {
        self.styles.last().copied().unwrap_or_else(plain_style)
    }

    fn push_style(&mut self, style: Style) {
        self.styles.push(style);
    }

    fn pop_style(&mut self) {
        if self.styles.len() > 1 {
            self.styles.pop();
        }
    }

    fn push_text(&mut self, text: &str, style: Style) {
        self.atoms.extend(InlineAtom::new(text, style));
    }

    fn handle(&mut self, event: Event<'_>) {
        match event {
            Event::Text(text) | Event::InlineHtml(text) | Event::FootnoteReference(text) => {
                let style = self.current_style();
                self.push_text(&text, style);
            }
            Event::Code(text) | Event::InlineMath(text) | Event::DisplayMath(text) => {
                self.push_text(&text, Style::default().fg(code_color()).bg(surface_bg()));
            }
            Event::SoftBreak | Event::HardBreak => {
                let style = self.current_style();
                self.push_text("\n", style);
            }
            Event::TaskListMarker(checked) => {
                let style = self.current_style();
                self.push_text(if checked { "☑ " } else { "☐ " }, style);
            }
            Event::Start(Tag::Emphasis) => {
                let style = self.current_style().add_modifier(Modifier::ITALIC);
                self.push_style(style);
            }
            Event::Start(Tag::Strong) => {
                let style = strong_style(self.current_style());
                self.push_style(style);
            }
            Event::Start(Tag::Strikethrough) => {
                let style = self.current_style().add_modifier(Modifier::CROSSED_OUT);
                self.push_style(style);
            }
            Event::Start(Tag::Link { .. } | Tag::Image { .. }) => {
                self.push_style(
                    Style::default()
                        .fg(tool_color())
                        .add_modifier(Modifier::UNDERLINED),
                );
            }
            Event::End(
                TagEnd::Emphasis
                | TagEnd::Strong
                | TagEnd::Strikethrough
                | TagEnd::Link
                | TagEnd::Image,
            ) => self.pop_style(),
            _ => {}
        }
    }
}
