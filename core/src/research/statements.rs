use std::ops::Range;

use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};
use unicode_segmentation::UnicodeSegmentation;

use super::seen::web_addresses;

const MARK_LIMIT_BYTES: usize = 200;
const CONTEXT_LIMIT_BYTES: usize = 400;
const CELL_BORDER: &str = " | ";

pub(super) struct CitedText {
    pub marks: Vec<Mark>,
    pub statements: Vec<Statement>,
    pub links: Vec<Link>,
    pub bare_addresses: Vec<String>,
    pub uncited_paragraphs: usize,
}

pub(super) struct Mark {
    pub place: Range<usize>,
    pub content: MarkContent,
    pub statement: Option<usize>,
}

pub(super) enum MarkContent {
    Passages(Vec<String>),
    Unreadable,
}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Statement {
    pub context: String,
    pub text: String,
    pub rest: String,
    pub quotes: Vec<String>,
    pub passages: Vec<String>,
}

pub(super) struct Link {
    pub place: Range<usize>,
    pub label: Range<usize>,
}

impl Mark {
    pub(super) fn passages(&self) -> &[String] {
        match &self.content {
            MarkContent::Passages(ids) => ids,
            MarkContent::Unreadable => &[],
        }
    }
}

impl CitedText {
    pub(super) fn read(body: &str) -> Self {
        let parser = parse(body);
        let definitions: Vec<Link> = parser
            .reference_definitions()
            .iter()
            .map(|(_, definition)| Link {
                place: definition.span.clone(),
                label: definition.span.start..definition.span.start,
            })
            .collect();
        let events: Vec<_> = parser.collect();
        let mut marks = marks_outside_code(body, &events);
        marks.retain(|mark| {
            !definitions
                .iter()
                .any(|link| link.place.contains(&mark.place.start))
        });
        let uncited_paragraphs = uncited_paragraphs(&events, &marks);
        let statements = statements_before(&mut marks, &events);
        let (mut links, bare_addresses) = links_in(&events);
        links.extend(definitions);
        links.sort_by_key(|link| link.place.start);
        Self {
            marks,
            statements,
            links,
            bare_addresses,
            uncited_paragraphs,
        }
    }
}

pub(super) fn plain_text(markdown: &str) -> String {
    parse(markdown).fold(String::new(), |text, (event, _)| text + shown(&event))
}

fn parse(text: &str) -> pulldown_cmark::OffsetIter<'_> {
    Parser::new_ext(
        text,
        Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS,
    )
    .into_offset_iter()
}

fn shown<'a>(event: &'a Event<'_>) -> &'a str {
    match event {
        Event::Text(text) | Event::Code(text) => text,
        Event::SoftBreak | Event::HardBreak => " ",
        Event::End(TagEnd::TableCell) => CELL_BORDER,
        Event::End(end) if !is_inline(*end) => "\n",
        Event::Start(_)
        | Event::End(_)
        | Event::InlineMath(_)
        | Event::DisplayMath(_)
        | Event::Html(_)
        | Event::InlineHtml(_)
        | Event::FootnoteReference(_)
        | Event::Rule
        | Event::TaskListMarker(_) => "",
    }
}

fn is_inline(tag: TagEnd) -> bool {
    matches!(
        tag,
        TagEnd::Emphasis
            | TagEnd::Strong
            | TagEnd::Strikethrough
            | TagEnd::Superscript
            | TagEnd::Subscript
            | TagEnd::Link
            | TagEnd::Image
    )
}

#[derive(Default)]
struct CitedBlocks {
    statements: Vec<Statement>,
    heading: String,
    table_head: String,
    text: String,
    cited_from: usize,
    cited_until: usize,
    last_statement: Option<usize>,
}

impl CitedBlocks {
    fn start_block(&mut self) {
        self.add_rest_of_sentence();
        self.text.clear();
        self.cited_until = 0;
        self.last_statement = None;
    }

    fn cite(&mut self, passages: &[String]) -> Option<usize> {
        self.add_rest_of_sentence();
        if let Some(statement) = self.cited_statement() {
            self.last_statement = Some(self.statements.len());
            self.statements.push(statement);
        }
        let index = self.last_statement?;
        let known = &mut self.statements.get_mut(index)?.passages;
        for id in passages {
            if !known.contains(id) {
                known.push(id.clone());
            }
        }
        Some(index)
    }

    fn add_rest_of_sentence(&mut self) {
        let Some(statement) = self
            .last_statement
            .and_then(|index| self.statements.get_mut(index))
        else {
            return;
        };
        let sentences = self.text.get(self.cited_from..).unwrap_or_default();
        let end = sentences
            .split_sentence_bound_indices()
            .map(|(start, sentence)| self.cited_from + start + sentence.len())
            .find(|end| *end >= self.cited_until);
        let rest = end
            .and_then(|end| self.text.get(self.cited_until..end))
            .filter(|rest| rest.contains(char::is_alphanumeric));
        statement.rest = without_separators(rest.unwrap_or_default());
    }

    fn follow_tag(&mut self, event: &Event<'_>) {
        match event {
            Event::End(TagEnd::Heading(_)) => self.heading.clone_from(&self.text),
            Event::End(TagEnd::TableHead) => self.table_head.clone_from(&self.text),
            Event::End(TagEnd::Table) => self.table_head.clear(),
            Event::End(TagEnd::TableCell) => {
                self.text.push_str(CELL_BORDER);
                return;
            }
            _ => {}
        }
        let same_block = match event {
            Event::Start(tag) => {
                let end = tag.to_end();
                is_inline(end) || end == TagEnd::TableCell
            }
            Event::End(end) => is_inline(*end),
            _ => true,
        };
        if !same_block {
            self.start_block();
        }
    }

    fn cited_statement(&mut self) -> Option<Statement> {
        let since_mark = self.text.get(self.cited_until..)?;
        if !since_mark.contains(char::is_alphanumeric) {
            return None;
        }
        let quotes = quotes_in(&self.text);
        let start = since_mark
            .split_sentence_bound_indices()
            .filter(|(_, sentence)| sentence.contains(char::is_alphanumeric))
            .map(|(start, _)| self.cited_until + start)
            .filter(|start| {
                !quotes
                    .iter()
                    .any(|quote| quote.start < *start && *start < quote.end)
            })
            .last()?;
        let before = self.text.get(..start)?;
        let kept = before.ceil_char_boundary(before.len().saturating_sub(CONTEXT_LIMIT_BYTES));
        let context = [&self.heading, &self.table_head, before.get(kept..)?]
            .map(str::trim)
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join("\n");
        let statement = Statement {
            context,
            text: without_separators(self.text.get(start..)?),
            rest: String::new(),
            quotes: quotes
                .into_iter()
                .filter(|quote| quote.start >= start)
                .filter_map(|quote| self.text.get(quote).map(str::to_owned))
                .collect(),
            passages: Vec::new(),
        };
        self.cited_from = start;
        self.cited_until = self.text.len();
        Some(statement)
    }
}

fn without_separators(text: &str) -> String {
    text.trim_start_matches(|ch: char| ch.is_whitespace() || ",.;:)|".contains(ch))
        .trim_end_matches(|ch: char| ch.is_whitespace() || ch == '|')
        .to_owned()
}

fn statements_before(marks: &mut [Mark], events: &[(Event<'_>, Range<usize>)]) -> Vec<Statement> {
    let mut blocks = CitedBlocks::default();
    let mut waiting = marks
        .iter_mut()
        .filter(|mark| !mark.passages().is_empty())
        .peekable();
    let mut mark_end = 0;
    for (event, place) in events {
        blocks.follow_tag(event);
        while waiting
            .next_if(|mark| mark.place.end <= place.start)
            .is_some()
        {}
        let begins_mark = |mark: &&mut Mark| {
            mark.place.contains(&place.start)
                && matches!(event, Event::Text(_) | Event::Start(Tag::Link { .. }))
        };
        if let Some(mark) = waiting.next_if(begins_mark) {
            mark_end = mark.place.end;
            mark.statement = blocks.cite(mark.passages());
        }
        if !matches!(event, Event::End(_)) {
            let in_mark = mark_end.saturating_sub(place.start);
            let text = shown(event).get(in_mark..).unwrap_or_default();
            blocks.text.push_str(text);
        }
    }
    blocks.statements
}

fn quotes_in(text: &str) -> Vec<Range<usize>> {
    let mut quotes = Vec::new();
    let mut open: Option<(usize, &[char])> = None;
    let mut before = None;
    for (at, ch) in text.char_indices() {
        open = match open {
            Some((start, closing)) if closing.contains(&ch) => {
                quotes.push(start..at);
                None
            }
            Some(quote) => Some(quote),
            None => closing_quote_signs(ch, before).map(|closing| (at + ch.len_utf8(), closing)),
        };
        before = Some(ch);
    }
    quotes
}

fn closing_quote_signs(sign: char, before: Option<char>) -> Option<&'static [char]> {
    match sign {
        '"' | '\u{201d}' if before.is_some_and(|ch| ch.is_ascii_alphanumeric()) => None,
        '"' | '\u{201c}' | '\u{201d}' => Some(&['"', '\u{201d}']),
        '\u{201e}' => Some(&['\u{201c}', '\u{201d}', '"']),
        '\u{ab}' => Some(&['\u{bb}']),
        '\u{300c}' => Some(&['\u{300d}']),
        '\u{300e}' => Some(&['\u{300f}']),
        _ => None,
    }
}

fn links_in(events: &[(Event<'_>, Range<usize>)]) -> (Vec<Link>, Vec<String>) {
    let mut links: Vec<Link> = Vec::new();
    let mut open: Vec<usize> = Vec::new();
    let mut bare_addresses = Vec::new();
    for (event, place) in events {
        let is_link = |end: TagEnd| matches!(end, TagEnd::Link | TagEnd::Image);
        if matches!(event, Event::End(end) if is_link(*end)) {
            open.pop();
        }
        for index in &open {
            if let Some(link) = links.get_mut(*index) {
                link.label = if link.label.is_empty() {
                    place.clone()
                } else {
                    link.label.start..link.label.end.max(place.end)
                };
            }
        }
        match event {
            Event::Start(tag) if is_link(tag.to_end()) => {
                open.push(links.len());
                links.push(Link {
                    place: place.clone(),
                    label: place.start..place.start,
                });
            }
            Event::Text(text) | Event::InlineHtml(text) | Event::Html(text) if open.is_empty() => {
                bare_addresses.extend(web_addresses(text).map(str::to_owned));
            }
            _ => {}
        }
    }
    (links, bare_addresses)
}

fn marks_outside_code(body: &str, events: &[(Event<'_>, Range<usize>)]) -> Vec<Mark> {
    let code: Vec<&Range<usize>> = events
        .iter()
        .filter(|(event, _)| matches!(event, Event::Code(_) | Event::Start(Tag::CodeBlock(_))))
        .map(|(_, place)| place)
        .collect();
    body.match_indices('[')
        .filter(|(start, _)| !code.iter().any(|place| place.contains(start)))
        .filter_map(|(start, _)| mark_at(body, start))
        .collect()
}

fn mark_at(body: &str, bracket: usize) -> Option<Mark> {
    let rest = body.get(bracket + 1..)?;
    let length = rest.find([']', '[', '\n'])?;
    if !rest.get(length..)?.starts_with(']') {
        return None;
    }
    let inside = rest
        .get(..length)
        .filter(|inside| inside.len() <= MARK_LIMIT_BYTES)?;
    let start = bracket - usize::from(is_escaped(body, bracket));
    Some(Mark {
        place: start..bracket + length + 2,
        content: mark_content(inside)?,
        statement: None,
    })
}

fn is_escaped(body: &str, at: usize) -> bool {
    body.get(..at).is_some_and(|before| {
        let slashes = before.len() - before.trim_end_matches('\\').len();
        slashes % 2 == 1
    })
}

fn mark_content(inside: &str) -> Option<MarkContent> {
    let words: Vec<&str> = inside
        .split([',', ';', ' ', '\\'])
        .filter(|word| !word.is_empty())
        .collect();
    let all_words = |test: fn(&str) -> bool| !words.is_empty() && words.iter().copied().all(test);
    if all_words(is_passage_id) {
        let ids = words.iter().map(|id| id.to_ascii_lowercase()).collect();
        return Some(MarkContent::Passages(ids));
    }
    let names_a_passage = inside
        .split(|ch: char| !ch.is_alphanumeric())
        .any(|word| word.starts_with('p') && is_passage_id(word));
    (names_a_passage || all_words(is_source_number)).then_some(MarkContent::Unreadable)
}

fn is_passage_id(word: &str) -> bool {
    word.strip_prefix(['p', 'P']).is_some_and(is_number)
}

fn is_source_number(word: &str) -> bool {
    let word = word.strip_prefix('^').unwrap_or(word);
    is_number(word.strip_suffix(['?', '!']).unwrap_or(word))
}

fn is_number(word: &str) -> bool {
    !word.is_empty() && word.bytes().all(|byte| byte.is_ascii_digit())
}

fn uncited_paragraphs(events: &[(Event<'_>, Range<usize>)], marks: &[Mark]) -> usize {
    events
        .iter()
        .filter(|(event, _)| matches!(event, Event::Start(Tag::Paragraph)))
        .filter(|(_, paragraph)| {
            !marks
                .iter()
                .any(|mark| !mark.passages().is_empty() && paragraph.contains(&mark.place.start))
        })
        .count()
}
