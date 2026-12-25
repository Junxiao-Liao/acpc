use acpc_protocol::orchestration::{
    CitationState, PassageOrigin, ResearchCitation, ResearchPassage,
};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::Line;
use rust_i18n::t;
use unicode_width::UnicodeWidthStr;

use super::lines::{address_lines, marked_lines, plain_lines};
use super::run_state::{ResearchRun, Source};
use super::view::ResearchView;
use crate::strings::research as strings;
use crate::tui_app::markdown::wrap_words;
use crate::tui_app::text_sanitize::sanitize_single_line;
use crate::tui_app::theme::{
    EMPTY_GUTTER, FOCUS_GUTTER, accent_color, focus_modifier, ok_color, row_focus_bg, text_color,
    text_faint_color, text_muted_color, text_muted_style, text_strong_color, text_strong_style,
    warn_color,
};

pub(super) fn source_lines(
    run: &ResearchRun,
    view: &ResearchView,
    width: usize,
) -> Vec<(Option<usize>, Line<'static>)> {
    let sources = run.sources();
    let selected = view.selected.min(sources.len().saturating_sub(1));
    let number_width = sources
        .iter()
        .filter_map(|source| source.number)
        .max()
        .map_or(0, |number| number.to_string().len() + 2);
    sources
        .iter()
        .enumerate()
        .flat_map(|(index, source)| {
            let focused = index == selected;
            let gutter = if focused { FOCUS_GUTTER } else { EMPTY_GUTTER };
            let number = source
                .number
                .map_or_else(String::new, |number| number.to_string());
            let mark = format!("{gutter}{number:<number_width$}");
            let head = head_lines(run, source, &mark, width);
            let body = if view.open_pages.contains(source.page) {
                let indent = " ".repeat(mark.width());
                let passages = source.passages.iter();
                passages
                    .flat_map(|passage| passage_lines(run, passage, &indent, width))
                    .collect()
            } else {
                Vec::new()
            };
            head.into_iter()
                .map(move |line| if focused { focused_line(line) } else { line })
                .chain(body)
                .chain([Line::default()])
                .map(move |line| (Some(index), line))
                .collect::<Vec<_>>()
        })
        .collect()
}

fn focused_line(line: Line<'static>) -> Line<'static> {
    let focus = Style::default().bg(row_focus_bg());
    if focus_modifier().is_empty() {
        return line.style(focus);
    }
    let inverted = focus.fg(text_strong_color()).add_modifier(focus_modifier());
    Line::styled(line.to_string(), inverted)
}

fn head_lines(
    run: &ResearchRun,
    source: &Source<'_>,
    mark: &str,
    width: usize,
) -> Vec<Line<'static>> {
    let indent = " ".repeat(mark.width());
    let title = text_strong_style().add_modifier(Modifier::BOLD);
    let title = marked_lines(mark, accent_color(), source.title, title, width);
    let address = address_lines(&indent, source.page, text_muted_style(), width);
    let problem = problem_of(run, source).map(|(text, color)| {
        let style = Style::default().fg(color);
        plain_lines(marked_lines(&indent, color, &text, style, width))
    });
    plain_lines(title)
        .into_iter()
        .chain(address)
        .chain(problem.into_iter().flatten())
        .collect()
}

fn problem_of(run: &ResearchRun, source: &Source<'_>) -> Option<(String, Color)> {
    let states: Vec<_> = source
        .passages
        .iter()
        .flat_map(|passage| citations_of(run, passage))
        .map(|citation| citation.state)
        .collect();
    if states.is_empty() {
        let not_cited = || (t!(strings::NOT_CITED).into_owned(), text_faint_color());
        return run.report.is_some().then(not_cited);
    }
    let problems = [
        (
            CitationState::NotSupported,
            strings::NOT_SUPPORTED,
            warn_color(),
        ),
        (
            CitationState::NotChecked,
            strings::NOT_CHECKED,
            text_muted_color(),
        ),
    ];
    problems.into_iter().find_map(|(problem, label, color)| {
        let count = states.iter().filter(|state| **state == problem).count();
        let text = || t!(label, count = count, all = states.len()).into_owned();
        (count > 0).then(|| (text(), color))
    })
}

fn citations_of<'a>(
    run: &'a ResearchRun,
    passage: &'a ResearchPassage,
) -> impl Iterator<Item = &'a ResearchCitation> {
    run.citations()
        .iter()
        .filter(|citation| citation.passage == passage.id)
}

fn passage_lines(
    run: &ResearchRun,
    passage: &ResearchPassage,
    indent: &str,
    width: usize,
) -> Vec<Line<'static>> {
    let bar = format!("{indent}│ ");
    let excerpt = passage.excerpt.lines().flat_map(|line| {
        let room = width.saturating_sub(bar.width()).max(8);
        wrap_words(&sanitize_single_line(line), room)
            .into_iter()
            .map(|row| Line::styled(format!("{bar}{}", row.text), text_color()))
    });
    let mut results: Vec<_> = citations_of(run, passage)
        .map(|citation| result_of(citation, passage))
        .collect();
    results.sort_by(|(_, _, one), (_, _, other)| one.cmp(other));
    results.dedup();
    let results = results.into_iter().flat_map(|(mark, color, text)| {
        let mark = format!("{indent}{mark} ");
        let style = Style::default().fg(color);
        plain_lines(marked_lines(&mark, color, &text, style, width))
    });
    std::iter::once(Line::default())
        .chain(excerpt)
        .chain(results)
        .collect()
}

fn result_of(
    citation: &ResearchCitation,
    passage: &ResearchPassage,
) -> (&'static str, Color, String) {
    let reason = citation.reason.as_deref();
    let (mark, color, text) = match (citation.state, reason) {
        (CitationState::Supported, _) => ("✓", ok_color(), t!(strings::SUPPORTS)),
        (CitationState::NotSupported, Some(reason)) => (
            "!",
            warn_color(),
            t!(strings::DOES_NOT_SUPPORT_BECAUSE, reason = reason),
        ),
        (CitationState::NotSupported, None) => ("!", warn_color(), t!(strings::DOES_NOT_SUPPORT)),
        (CitationState::NotChecked, Some(reason)) => (
            "?",
            text_muted_color(),
            t!(strings::UNCHECKED_BECAUSE, reason = reason),
        ),
        (CitationState::NotChecked, None) if passage.origin == PassageOrigin::Unseen => (
            "?",
            text_muted_color(),
            t!(strings::UNCHECKED_PAGE_NOT_OPENED),
        ),
        (CitationState::NotChecked, None) => ("?", text_muted_color(), t!(strings::UNCHECKED)),
    };
    (mark, color, text.into_owned())
}
