use std::cmp::Reverse;
use std::ops::Range;

use acpc_protocol::orchestration::{CitationState, ResearchCitation, ResearchPassage};
use rust_i18n::t;

use super::review::{CITATION_LIMIT, ReportDraft};
use super::seen::page_address;
use super::statements::{Link, Mark, MarkContent, Statement};
use super::strings::{
    NO_CITATION, NO_CITATION_CHECKED, NOT_CHECKED_MARK, NOT_SUPPORTED_MARK, SOURCES_HEADING,
};

pub(super) struct WrittenReport {
    pub title: String,
    pub markdown: String,
    pub citations: Vec<ResearchCitation>,
    pub uncited_paragraphs: usize,
}

pub(super) struct Judgement {
    pub state: CitationState,
    pub reason: Option<String>,
}

pub(super) fn write_report(
    draft: &ReportDraft,
    saved: &[ResearchPassage],
    judge: impl Fn(Option<&Statement>, &ResearchPassage) -> Judgement,
) -> WrittenReport {
    let text = &draft.text;
    let mut sources = Vec::new();
    let mut citations_left = 0..CITATION_LIMIT;
    let citations_by_mark: Vec<Vec<ResearchCitation>> = text
        .marks
        .iter()
        .map(|mark| {
            let statement = mark.statement.and_then(|index| text.statements.get(index));
            mark.passages()
                .iter()
                .filter_map(|id| saved.iter().find(|passage| passage.id == *id))
                .zip(citations_left.by_ref())
                .map(|(passage, _)| {
                    let Judgement { state, reason } = judge(statement, passage);
                    ResearchCitation {
                        source: source_number(&mut sources, passage),
                        passage: passage.id.clone(),
                        state,
                        reason,
                    }
                })
                .collect()
        })
        .collect();
    let any_checked = citations_by_mark
        .iter()
        .flatten()
        .any(|citation| citation.state != CitationState::NotChecked);
    let marks = text
        .marks
        .iter()
        .zip(&citations_by_mark)
        .map(|(mark, citations)| written_mark(&draft.body, mark, citations, any_checked));
    let body = with_changes(
        &draft.body,
        marks
            .chain(text.links.iter().flat_map(without_link))
            .collect(),
    );
    let citations: Vec<_> = citations_by_mark.into_iter().flatten().collect();
    WrittenReport {
        title: draft.title.clone(),
        markdown: whole_report(&draft.title, body.trim(), &sources, &citations),
        uncited_paragraphs: text.uncited_paragraphs,
        citations,
    }
}

fn source_number<'a>(
    sources: &mut Vec<&'a ResearchPassage>,
    passage: &'a ResearchPassage,
) -> usize {
    let page = page_address(&passage.url);
    let known = sources
        .iter()
        .position(|source| page_address(&source.url) == page);
    known.unwrap_or_else(|| {
        sources.push(passage);
        sources.len() - 1
    }) + 1
}

fn written_mark(
    body: &str,
    mark: &Mark,
    citations: &[ResearchCitation],
    any_checked: bool,
) -> (Range<usize>, String) {
    let Range { start, end } = mark.place.clone();
    let mut text = match &mark.content {
        MarkContent::Unreadable => {
            let inside = body.get(start..end).unwrap_or_default();
            format!("({})", inside.trim_matches(['[', ']', '\\']))
        }
        MarkContent::Passages(_) => citations
            .iter()
            .map(|citation| format!("[{}{}]", citation.source, sign(citation.state, any_checked)))
            .collect(),
    };
    if text.is_empty() {
        let before = body.get(..start).unwrap_or_default();
        return (before.trim_end_matches(' ').len()..end, text);
    }
    if body
        .get(end..)
        .is_some_and(|rest| rest.starts_with(['(', ':']))
    {
        text.push(' ');
    }
    (start..end, text)
}

fn sign(state: CitationState, any_checked: bool) -> &'static str {
    match state {
        CitationState::NotSupported => "!",
        CitationState::NotChecked if any_checked => "?",
        CitationState::NotChecked | CitationState::Supported => "",
    }
}

fn without_link(link: &Link) -> [(Range<usize>, String); 2] {
    [
        (link.place.start..link.label.start, String::new()),
        (link.label.end..link.place.end, String::new()),
    ]
}

fn with_changes(body: &str, mut changes: Vec<(Range<usize>, String)>) -> String {
    changes.sort_by_key(|(place, _)| (place.start, Reverse(place.end)));
    let mut text = String::with_capacity(body.len());
    let mut copied = 0;
    for (place, new_text) in changes {
        if place.end <= copied {
            continue;
        }
        text.push_str(body.get(copied..place.start).unwrap_or_default());
        text.push_str(&new_text);
        copied = place.end;
    }
    text.push_str(body.get(copied..).unwrap_or_default());
    text
}

fn whole_report(
    title: &str,
    body: &str,
    sources: &[&ResearchPassage],
    citations: &[ResearchCitation],
) -> String {
    let has = |state| citations.iter().any(|citation| citation.state == state);
    let nothing_checked = !has(CitationState::Supported) && !has(CitationState::NotSupported);
    let note = if citations.is_empty() {
        Some(NO_CITATION)
    } else {
        nothing_checked.then_some(NO_CITATION_CHECKED)
    };
    let marks = [
        (CitationState::NotChecked, NOT_CHECKED_MARK),
        (CitationState::NotSupported, NOT_SUPPORTED_MARK),
    ]
    .into_iter()
    .filter(|(state, _)| !nothing_checked && has(*state))
    .map(|(_, explanation)| t!(explanation).into_owned())
    .collect::<Vec<_>>()
    .join(" · ");
    let sources = sources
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
    [
        Some(format!("# {}", escaped(title))),
        note.map(|note| format!("*{}*", t!(note))),
        Some(body.to_owned()),
        (!sources.is_empty()).then(|| format!("## {}\n\n{sources}", t!(SOURCES_HEADING))),
        (!marks.is_empty()).then(|| format!("*{marks}*")),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join("\n\n")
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
