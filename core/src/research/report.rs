use std::ops::Range;

use acpc_protocol::orchestration::{
    CitationState, RESEARCH_TITLE_LIMIT_BYTES, ResearchCitation, ResearchPassage,
};
use pulldown_cmark::{Event, Options, Parser, Tag};
use rust_i18n::t;

use super::seen::page_address;
use super::state::ReportDraft;
use super::strings::{NO_CITATION_CHECKED, SOURCES_HEADING};

const MARK_LIMIT_BYTES: usize = 200;

pub(super) struct WrittenReport {
    pub title: String,
    pub markdown: String,
    pub citations: Vec<ResearchCitation>,
    pub uncited_paragraphs: usize,
}

struct Mark {
    place: Range<usize>,
    content: MarkContent,
}

enum MarkContent {
    Passages(Vec<String>),
    Number,
}

#[derive(Default)]
struct Citations<'a> {
    sources: Vec<&'a ResearchPassage>,
    citations: Vec<ResearchCitation>,
}

pub(super) fn draft_from_answer(answer: &str, question: &str) -> ReportDraft {
    let before_code = answer.split("```").next().unwrap_or(answer);
    let heading = before_code
        .match_indices("# ")
        .map(|(start, _)| start)
        .find(|start| before_code.get(..*start).is_some_and(ends_a_line));
    let (title, body) = heading
        .and_then(|start| answer.get(start + 2..))
        .map(|report| report.split_once('\n').unwrap_or((report, "")))
        .filter(|(title, _)| !title.trim().is_empty())
        .unwrap_or((question, answer));
    let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
    let end = title.floor_char_boundary(RESEARCH_TITLE_LIMIT_BYTES);
    ReportDraft {
        title: title.get(..end).unwrap_or_default().to_owned(),
        body: body.to_owned(),
    }
}

fn ends_a_line(text: &str) -> bool {
    text.is_empty() || text.ends_with('\n')
}

pub(super) fn write_report(title: &str, body: &str, passages: &[ResearchPassage]) -> WrittenReport {
    let body = without_repeated_title(body, title);
    let marks = marks_outside_code(body);
    let mut citations = Citations::default();
    let mut text = String::with_capacity(body.len());
    let mut copied = 0;
    for mark in &marks {
        text.push_str(body.get(copied..mark.place.start).unwrap_or_default());
        let written = match &mark.content {
            MarkContent::Number => format!(
                "\\[{}\\]",
                body.get(mark.place.start + 1..mark.place.end - 1)
                    .unwrap_or_default()
            ),
            MarkContent::Passages(ids) => citations.cite(ids, passages),
        };
        if written.is_empty() {
            text.truncate(text.trim_end_matches(' ').len());
        }
        text.push_str(&written);
        copied = mark.place.end;
        let next = body.get(copied..).and_then(|rest| rest.chars().next());
        if !written.is_empty() && matches!(next, Some('(' | ':')) {
            text.push(' ');
        }
    }
    text.push_str(body.get(copied..).unwrap_or_default());
    WrittenReport {
        title: title.to_owned(),
        markdown: citations.around(title, text.trim()),
        uncited_paragraphs: uncited_paragraphs(body, &marks),
        citations: citations.citations,
    }
}

impl<'a> Citations<'a> {
    fn cite(&mut self, ids: &[String], passages: &'a [ResearchPassage]) -> String {
        ids.iter()
            .filter_map(|id| passages.iter().find(|passage| passage.id == *id))
            .map(|passage| {
                let source = self.source_number(passage);
                self.citations.push(ResearchCitation {
                    source,
                    passage: passage.id.clone(),
                    state: CitationState::NotChecked,
                });
                format!("[{source}]")
            })
            .collect()
    }

    fn source_number(&mut self, passage: &'a ResearchPassage) -> usize {
        let page = page_address(&passage.url);
        let known = self
            .sources
            .iter()
            .position(|source| page_address(&source.url) == page);
        known.unwrap_or_else(|| {
            self.sources.push(passage);
            self.sources.len() - 1
        }) + 1
    }

    fn around(&self, title: &str, text: &str) -> String {
        let heading = format!("# {}", escaped(title));
        if self.sources.is_empty() {
            return format!("{heading}\n\n{text}");
        }
        let sources = self
            .sources
            .iter()
            .enumerate()
            .map(|(index, source)| {
                format!(
                    "{}. [{}]({})",
                    index + 1,
                    escaped(&source.title),
                    link_target(&source.url)
                )
            })
            .collect::<Vec<_>>()
            .join("\n");
        format!(
            "{heading}\n\n*{}*\n\n{text}\n\n## {}\n\n{sources}",
            t!(NO_CITATION_CHECKED),
            t!(SOURCES_HEADING),
        )
    }
}

fn parse(text: &str) -> impl Iterator<Item = (Event<'_>, Range<usize>)> {
    Parser::new_ext(
        text,
        Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS,
    )
    .into_offset_iter()
}

fn without_repeated_title<'a>(body: &'a str, title: &str) -> &'a str {
    let body = body.trim();
    body.strip_prefix("# ")
        .map(|rest| rest.split_once('\n').unwrap_or((rest, "")))
        .filter(|(first, _)| first.trim() == title.trim())
        .map_or(body, |(_, rest)| rest.trim_start())
}

fn marks_outside_code(body: &str) -> Vec<Mark> {
    let code: Vec<Range<usize>> = parse(body)
        .filter(|(event, _)| matches!(event, Event::Code(_) | Event::Start(Tag::CodeBlock(_))))
        .map(|(_, place)| place)
        .collect();
    body.match_indices('[')
        .filter(|(start, _)| {
            !code.iter().any(|place| place.contains(start)) && !is_escaped(body, *start)
        })
        .filter_map(|(start, _)| mark_at(body, start))
        .collect()
}

fn is_escaped(body: &str, at: usize) -> bool {
    body.get(..at).is_some_and(|before| {
        let slashes = before.len() - before.trim_end_matches('\\').len();
        slashes % 2 == 1
    })
}

fn mark_at(body: &str, start: usize) -> Option<Mark> {
    let rest = body.get(start + 1..)?;
    let length = rest.find([']', '[', '\n'])?;
    let inside = rest
        .get(..length)
        .filter(|inside| inside.len() <= MARK_LIMIT_BYTES)?;
    if !rest.get(length..)?.starts_with(']') {
        return None;
    }
    let words: Vec<&str> = inside
        .split([',', ';', ' '])
        .filter(|word| !word.is_empty())
        .collect();
    let all_words = |test: fn(&str) -> bool| !words.is_empty() && words.iter().copied().all(test);
    let content = if all_words(is_passage_id) {
        MarkContent::Passages(words.iter().map(|id| id.to_ascii_lowercase()).collect())
    } else if all_words(is_number) {
        MarkContent::Number
    } else {
        return None;
    };
    Some(Mark {
        place: start..start + length + 2,
        content,
    })
}

fn is_passage_id(word: &str) -> bool {
    word.strip_prefix(['p', 'P']).is_some_and(is_number)
}

fn is_number(word: &str) -> bool {
    !word.is_empty() && word.bytes().all(|byte| byte.is_ascii_digit())
}

fn uncited_paragraphs(body: &str, marks: &[Mark]) -> usize {
    parse(body)
        .filter(|(event, _)| matches!(event, Event::Start(Tag::Paragraph)))
        .filter(|(_, paragraph)| {
            !marks.iter().any(|mark| {
                matches!(mark.content, MarkContent::Passages(_))
                    && paragraph.contains(&mark.place.start)
            })
        })
        .count()
}

fn escaped(text: &str) -> String {
    text.chars()
        .flat_map(|ch| {
            let slash = matches!(ch, '\\' | '[' | ']' | '*' | '_' | '`' | '<').then_some('\\');
            slash.into_iter().chain(std::iter::once(ch))
        })
        .collect()
}

fn link_target(url: &str) -> String {
    let url = url.replace('<', "%3C").replace('>', "%3E");
    if url.contains(['(', ')']) {
        format!("<{url}>")
    } else {
        url
    }
}
