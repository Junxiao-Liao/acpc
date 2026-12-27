use acpc_protocol::orchestration::{
    CheckingAgent, CitationState, PassageOrigin, RESEARCH_TITLE_LIMIT_BYTES, ResearchPassage,
};
use rust_i18n::t;
use unicode_segmentation::UnicodeSegmentation;

use super::checker::{CheckTask, CheckedStatement, StatementToCheck, check_tasks};
use super::instructions::{repair_report, report_refused};
use super::report::{Judgement, WrittenReport, write_report};
use super::seen::{comparable, page_address};
use super::statements::{CitedText, MarkContent, Statement, plain_text};
use super::strings::QUOTE_NOT_IN_PASSAGE;

const REFUSAL_LIMIT: usize = 3;
const SOURCE_LIMIT: usize = 300;
pub(super) const CITATION_LIMIT: usize = 1000;
const LISTED_PROBLEMS: usize = 20;
const PLACE_LIMIT_BYTES: usize = 200;
const SHORTEST_CHECKED_QUOTE: usize = 8;

pub(super) struct ReportDraft {
    pub title: String,
    pub body: String,
    pub text: CitedText,
}

pub(super) enum AfterAnswer {
    Check(Vec<CheckTask>),
    Continue(String),
    Over { reported: bool },
}

#[derive(Default)]
pub(super) struct ReportReview {
    accepted: Option<ReportDraft>,
    not_accepted: Option<ReportDraft>,
    refusals: usize,
    publishes_with_tool: bool,
    waits_for_check: bool,
    repair_requested: bool,
    checked: Vec<CheckedStatement>,
    pub(super) checked_by: Option<CheckingAgent>,
}

impl ReportDraft {
    pub(super) fn new(title: &str, body: &str) -> Self {
        let body = body.trim();
        let body = body
            .strip_prefix("# ")
            .map(|rest| rest.split_once('\n').unwrap_or((rest, "")))
            .filter(|(first, _)| first.trim() == title.trim())
            .map_or(body, |(_, rest)| rest.trim_start())
            .to_owned();
        let text = CitedText::read(&body);
        let title = title.replace('[', "(").replace(']', ")");
        Self { title, body, text }
    }

    fn from_answer(answer: &str, question: &str) -> Self {
        let (title, body) = titled_report(answer).unwrap_or((question, answer));
        let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
        Self::new(start_of(&title, RESEARCH_TITLE_LIMIT_BYTES), body)
    }

    fn cites_something(&self) -> bool {
        self.text
            .marks
            .iter()
            .any(|mark| !mark.passages().is_empty())
    }
}

impl ReportReview {
    pub(super) fn publish(
        &mut self,
        draft: ReportDraft,
        saved: &[ResearchPassage],
    ) -> Result<(), String> {
        self.publishes_with_tool = true;
        self.offer(draft, saved)
    }

    pub(super) fn has_accepted_report(&self) -> bool {
        self.accepted.is_some()
    }

    pub(super) fn publishes_with_tool(&self) -> bool {
        self.publishes_with_tool
    }

    pub(super) fn repair_requested(&self) -> bool {
        self.repair_requested
    }

    pub(super) fn lead_answered(
        &mut self,
        answer: &str,
        question: &str,
        saved: &[ResearchPassage],
        most_tasks: usize,
    ) -> AfterAnswer {
        let draft = if self.waits_for_check {
            None
        } else if self.publishes_with_tool {
            self.not_accepted.take()
        } else {
            self.draft_in(answer, question)
                .or_else(|| self.not_accepted.take())
        };
        if let Some(draft) = draft
            && let Err(prompt) = self.offer(draft, saved)
        {
            return AfterAnswer::Continue(prompt);
        }
        if !std::mem::take(&mut self.waits_for_check) {
            return self.over();
        }
        let tasks = check_tasks(self.statements_to_check(saved), saved, most_tasks);
        if tasks.is_empty() {
            self.after_check()
        } else {
            AfterAnswer::Check(tasks)
        }
    }

    pub(super) fn keep_draft(&mut self, answer: &str, question: &str) {
        let draft = ReportDraft::from_answer(answer, question);
        let is_report = titled_report(answer).is_some() && draft.cites_something();
        if is_report && !self.publishes_with_tool {
            self.not_accepted = Some(draft);
        }
    }

    pub(super) fn add_checked(&mut self, statements: Vec<CheckedStatement>, by: CheckingAgent) {
        if !statements.is_empty() {
            self.checked.extend(statements);
            self.checked_by = Some(by);
        }
    }

    pub(super) fn after_check(&mut self) -> AfterAnswer {
        let problems = self.unsupported_statements();
        if self.repair_requested || problems.is_empty() {
            return self.over();
        }
        match repair_report(&listed(&problems)) {
            Ok(prompt) => {
                self.repair_requested = true;
                AfterAnswer::Continue(prompt)
            }
            Err(_) => self.over(),
        }
    }

    pub(super) fn written(&self, saved: &[ResearchPassage]) -> Option<WrittenReport> {
        let draft = self.accepted.as_ref().or(self.not_accepted.as_ref())?;
        Some(write_report(draft, saved, |statement, passage| {
            self.judgement(statement, passage, saved)
        }))
    }

    fn over(&self) -> AfterAnswer {
        AfterAnswer::Over {
            reported: self.accepted.is_some(),
        }
    }

    fn offer(&mut self, draft: ReportDraft, saved: &[ResearchPassage]) -> Result<(), String> {
        let problems = problems_in(&draft, saved);
        if !problems.is_empty() && self.refusals < REFUSAL_LIMIT {
            self.refusals += 1;
            self.not_accepted = Some(draft);
            return Err(
                report_refused(&listed(&problems)).unwrap_or_else(|error| format!("{error:#}"))
            );
        }
        self.not_accepted = None;
        self.accepted = Some(draft);
        self.waits_for_check = true;
        Ok(())
    }

    fn draft_in(&self, answer: &str, question: &str) -> Option<ReportDraft> {
        let draft = ReportDraft::from_answer(answer, question);
        let is_report = draft.cites_something()
            || self.accepted.is_none()
                && (self.not_accepted.is_none() || titled_report(answer).is_some());
        (is_report && !answer.trim().is_empty()).then_some(draft)
    }

    fn statements_to_check(&self, saved: &[ResearchPassage]) -> Vec<StatementToCheck> {
        let statements = self
            .accepted
            .iter()
            .flat_map(|draft| &draft.text.statements);
        let mut to_check: Vec<StatementToCheck> = Vec::new();
        for statement in statements {
            let passages: Vec<String> = cited(statement, saved)
                .filter(|passage| passage.origin != PassageOrigin::Unseen)
                .map(|passage| passage.id.clone())
                .collect();
            let known = self.checked_before(statement).is_some()
                || to_check.iter().any(|other| other.statement == *statement);
            if !known && !passages.is_empty() && wrong_quote(statement, saved).is_none() {
                to_check.push(StatementToCheck {
                    statement: statement.clone(),
                    passages,
                });
            }
        }
        to_check
    }

    fn checked_before(&self, statement: &Statement) -> Option<&CheckedStatement> {
        self.checked
            .iter()
            .find(|checked| checked.about.statement == *statement)
    }

    fn unsupported_statements(&self) -> Vec<String> {
        self.accepted
            .iter()
            .flat_map(|draft| &draft.text.statements)
            .filter_map(|statement| self.checked_before(statement))
            .filter(|checked| !checked.supported)
            .map(|checked| {
                let marks: String = checked
                    .about
                    .passages
                    .iter()
                    .map(|id| format!("[{id}]"))
                    .collect();
                let reason = checked.reason.as_deref().unwrap_or("not supported");
                format!("{} {marks}: {reason}", place(&checked.about.statement.text))
            })
            .collect()
    }

    fn judgement(
        &self,
        statement: Option<&Statement>,
        passage: &ResearchPassage,
        saved: &[ResearchPassage],
    ) -> Judgement {
        let not_checked = Judgement {
            state: CitationState::NotChecked,
            reason: None,
        };
        let Some(statement) = statement else {
            return not_checked;
        };
        if wrong_quote(statement, saved).is_some() {
            return Judgement {
                state: CitationState::NotSupported,
                reason: Some(t!(QUOTE_NOT_IN_PASSAGE).into_owned()),
            };
        }
        match self.checked_before(statement) {
            Some(checked) if checked.about.passages.contains(&passage.id) => Judgement {
                state: if checked.supported {
                    CitationState::Supported
                } else {
                    CitationState::NotSupported
                },
                reason: checked.reason.clone(),
            },
            _ => not_checked,
        }
    }
}

fn ends_a_line(text: &str) -> bool {
    text.is_empty() || text.ends_with('\n')
}

fn cited<'a>(
    statement: &'a Statement,
    saved: &'a [ResearchPassage],
) -> impl Iterator<Item = &'a ResearchPassage> {
    statement
        .passages
        .iter()
        .filter_map(|id| saved.iter().find(|passage| passage.id == *id))
}

fn titled_report(answer: &str) -> Option<(&str, &str)> {
    let before_code = answer.split("```").next().unwrap_or(answer);
    before_code
        .match_indices("# ")
        .map(|(start, _)| start)
        .find(|start| before_code.get(..*start).is_some_and(ends_a_line))
        .and_then(|start| answer.get(start + 2..))
        .map(|report| report.split_once('\n').unwrap_or((report, "")))
        .filter(|(title, _)| !title.trim().is_empty())
}

fn problems_in(draft: &ReportDraft, saved: &[ResearchPassage]) -> Vec<String> {
    let text = &draft.text;
    let written = |mark: &std::ops::Range<usize>| draft.body.get(mark.clone()).unwrap_or_default();
    let is_saved = |id: &str| saved.iter().any(|passage| passage.id == id);
    let mut problems = Vec::new();
    for mark in &text.marks {
        let statement = mark.statement.and_then(|index| text.statements.get(index));
        let after =
            statement.map_or_default(|statement| format!(" (after {})", place(&statement.text)));
        if matches!(mark.content, MarkContent::Unreadable) {
            problems.push(format!("{} is not a passage id", written(&mark.place)));
        }
        problems.extend(
            mark.passages()
                .iter()
                .filter(|id| !is_saved(id))
                .map(|id| format!("[{id}] is not a saved passage{after}")),
        );
    }
    problems.extend(
        text.statements
            .iter()
            .filter_map(|statement| wrong_quote(statement, saved))
            .map(|quote| {
                format!(
                    "no passage cited there has the quoted words {}",
                    place(quote)
                )
            }),
    );
    let links = text
        .links
        .iter()
        .filter(|link| !text.marks.iter().any(|mark| mark.place == link.place))
        .map(|link| written(&link.place));
    problems.extend(
        links
            .chain(text.bare_addresses.iter().map(String::as_str))
            .map(|link| format!("remove the link {}", place(link))),
    );
    let ids: Vec<&String> = text
        .marks
        .iter()
        .flat_map(super::statements::Mark::passages)
        .collect();
    if ids.is_empty() && !saved.is_empty() {
        problems.push("no statement cites a passage".to_owned());
    }
    if ids.len() > CITATION_LIMIT {
        problems.push(format!(
            "{} citations; a report has at most {CITATION_LIMIT}",
            ids.len()
        ));
    }
    let mut pages: Vec<&str> = saved
        .iter()
        .filter(|passage| ids.contains(&&passage.id))
        .map(|passage| page_address(&passage.url))
        .collect();
    pages.sort_unstable();
    pages.dedup();
    if pages.len() > SOURCE_LIMIT {
        problems.push(format!(
            "{} cited pages; a report has at most {SOURCE_LIMIT}",
            pages.len()
        ));
    }
    problems
}

fn wrong_quote<'a>(statement: &'a Statement, saved: &[ResearchPassage]) -> Option<&'a str> {
    let passages: Vec<String> = cited(statement, saved)
        .flat_map(|passage| [passage.excerpt.clone(), plain_text(&passage.excerpt)])
        .map(|text| without_brackets(&text))
        .collect();
    let is_in = |passage: &String, quote: &str| {
        without_brackets(quote)
            .split("...")
            .map(|part| part.trim_matches(|ch: char| !ch.is_alphanumeric()))
            .all(|part| passage.contains(part))
    };
    statement
        .quotes
        .iter()
        .filter(|_| !passages.is_empty())
        .filter(|quote| length_in_half_words(quote) >= SHORTEST_CHECKED_QUOTE)
        .find(|quote| !passages.iter().any(|passage| is_in(passage, quote)))
        .map(String::as_str)
}

fn without_brackets(text: &str) -> String {
    comparable(text).replace(['[', ']'], "")
}

fn length_in_half_words(text: &str) -> usize {
    let is_ideograph = |word: &str| !word.is_ascii() && word.chars().count() == 1;
    text.unicode_words()
        .map(|word| if is_ideograph(word) { 1 } else { 2 })
        .sum()
}

fn listed(problems: &[String]) -> String {
    let more = problems.len().saturating_sub(LISTED_PROBLEMS);
    problems
        .iter()
        .take(LISTED_PROBLEMS)
        .cloned()
        .chain((more > 0).then(|| format!("and {more} more")))
        .map(|problem| format!("- {problem}"))
        .collect::<Vec<_>>()
        .join("\n")
}

fn place(text: &str) -> String {
    let shown = start_of(text, PLACE_LIMIT_BYTES);
    let cut = if shown.len() < text.len() { "..." } else { "" };
    format!("\"{shown}{cut}\"")
}

fn start_of(text: &str, limit: usize) -> &str {
    text.get(..text.floor_char_boundary(limit)).unwrap_or(text)
}
