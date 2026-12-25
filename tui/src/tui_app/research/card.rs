use acpc_core::research::RESEARCH_SCOPE;
use acpc_protocol::orchestration::{
    CitationState, QuestionState, ResearchActivityKind, ResearchEndReason, ResearchStep,
};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::Span;
use rust_i18n::t;
use unicode_width::UnicodeWidthStr;
use uuid::Uuid;

use super::lines::{EMPTY_MARK, fact_lines, marked_lines, text_lines};
use super::run_state::{Report, ResearchRun, RunEnd};
use crate::research_text::{question_mark, source_count};
use crate::strings::research as strings;
use crate::tui_app::markdown::render_markdown_wrapped;
use crate::tui_app::render::truncate_width;
use crate::tui_app::selection::RenderedLine;
use crate::tui_app::state::{TranscriptItem, TuiState};
use crate::tui_app::text_sanitize::sanitize_single_line;
use crate::tui_app::theme::{
    accent_style, err_color, ok_color, text_color, text_faint_color, text_muted_color,
    text_muted_style, text_strong_style, tool_color, warn_color, warn_style,
};
use crate::tui_app::worker_display::worker_needs_approval;

const NARROW: usize = 70;
const ROWS_OF_FIRST_PARAGRAPH: usize = 4;
const MORE_FOLLOWS: &str = " …";

pub(crate) struct CardLines {
    pub lines: Vec<RenderedLine>,
    pub code_blocks: Vec<String>,
}

pub(crate) fn research_card(state: &TuiState, turn_id: Uuid, width: usize) -> CardLines {
    let Some(run) = state.streaming.research_runs.get(&turn_id) else {
        return CardLines {
            lines: Vec::new(),
            code_blocks: Vec::new(),
        };
    };
    let latest = state
        .streaming
        .transcript
        .iter()
        .rev()
        .find_map(|item| match item {
            TranscriptItem::Research(turn_id) => Some(*turn_id),
            _ => None,
        });
    let hints = latest == Some(turn_id) && state.overlay.pending_permissions.is_empty();
    let mut card = match (&run.report, &run.end) {
        (Some(report), _) => finished_card(run, report, state.streaming.full_detail, width),
        (None, Some(end)) => ended_card(run, end, width),
        (None, None) => running_card(state, turn_id, run, width),
    };
    let hint = match (&run.report, &run.end) {
        (Some(_), _) => (!state.streaming.full_detail).then_some(strings::OPEN_REPORT),
        (None, Some(_)) if run.passages.is_empty() && run.activity.is_empty() => None,
        (None, _) => Some(strings::OPEN_SOURCES),
    };
    let can_continue = run.report.is_none() && run.end.is_some();
    let hints = [hint, can_continue.then_some(strings::CONTINUE_HINT)]
        .into_iter()
        .flatten()
        .filter(|_| hints)
        .flat_map(|hint| text_lines(&t!(hint), Style::default().fg(text_faint_color()), width));
    card.lines = card
        .lines
        .into_iter()
        .chain(hints)
        .map(|line| line.with_research(turn_id))
        .chain([RenderedLine::empty()])
        .collect();
    card
}

fn running_card(state: &TuiState, turn_id: Uuid, run: &ResearchRun, width: usize) -> CardLines {
    let waits_for_approval =
        agents_of(state, turn_id).any(|node| worker_needs_approval(state, node));
    let (mark, color) = if waits_for_approval {
        ("! ", warn_color())
    } else {
        ("● ", tool_color())
    };
    let mut lines = headline(mark, color, &t!(strings::TITLE), run, width);
    lines.extend(question_lines(run, width));
    let now = if waits_for_approval {
        text_lines(&t!(strings::APPROVAL_NEEDED), warn_style(), width)
    } else {
        let now = current_work(state, turn_id, run);
        let now = truncate_width(&now, width.saturating_sub(EMPTY_MARK.len() + 1));
        text_lines(&now, accent_style(), width)
    };
    lines.extend(now);
    CardLines {
        lines,
        code_blocks: Vec::new(),
    }
}

fn agents_of(
    state: &TuiState,
    turn_id: Uuid,
) -> impl Iterator<Item = &crate::tui_app::worker_tree::WorkerNode> {
    let turn_id = turn_id.to_string();
    state
        .streaming
        .workers
        .values()
        .filter(move |node| state.research_scope(&node.session_id) == Some(turn_id.as_str()))
}

fn current_work(state: &TuiState, turn_id: Uuid, run: &ResearchRun) -> String {
    match run.step {
        ResearchStep::Write => return t!(strings::WRITING).into_owned(),
        ResearchStep::Check => return t!(strings::CHECKING).into_owned(),
        ResearchStep::Repair => return t!(strings::CORRECTING).into_owned(),
        ResearchStep::Research => {}
    }
    let slot_of_lead = agents_of(state, turn_id)
        .filter(|node| node.parent_session_id.starts_with(RESEARCH_SCOPE))
        .find_map(|node| node.awaited_slot.clone());
    if let Some(slot) = slot_of_lead {
        return slot;
    }
    match run.activity.last() {
        Some(activity) => match activity.kind {
            ResearchActivityKind::Page => short_address(&activity.text),
            ResearchActivityKind::Search => {
                let query = sanitize_single_line(&activity.text);
                t!(strings::SEARCH, query = query).into_owned()
            }
        },
        None if run.questions.is_empty() => t!(strings::MAKING_A_PLAN).into_owned(),
        None => String::new(),
    }
}

fn short_address(url: &str) -> String {
    let address = url.split_once("://").map_or(url, |(_, address)| address);
    sanitize_single_line(address.trim_end_matches('/'))
}

fn question_lines(run: &ResearchRun, width: usize) -> Vec<RenderedLine> {
    if run.questions.is_empty() {
        return Vec::new();
    }
    if width < NARROW {
        let answered = run
            .questions
            .iter()
            .filter(|question| question.state == QuestionState::Answered)
            .count();
        let summary = t!(
            strings::QUESTIONS_ANSWERED,
            answered = answered,
            count = run.questions.len()
        );
        return text_lines(&summary, text_muted_style(), width);
    }
    all_questions(run, EMPTY_MARK, width)
}

pub(super) fn all_questions(run: &ResearchRun, indent: &str, width: usize) -> Vec<RenderedLine> {
    run.questions
        .iter()
        .flat_map(|question| {
            let (color, style) = match question.state {
                QuestionState::Open => (text_muted_color(), Style::default().fg(text_color())),
                QuestionState::Answered => (ok_color(), text_muted_style()),
                QuestionState::Unanswered => (warn_color(), text_muted_style()),
            };
            let mark = format!("{indent}{} ", question_mark(question.state));
            marked_lines(&mark, color, &question.text, style, width)
        })
        .collect()
}

fn ended_card(run: &ResearchRun, end: &RunEnd, width: usize) -> CardLines {
    let (mark, color, title) = match end.reason {
        ResearchEndReason::Stopped => ("⊘ ", text_muted_color(), strings::STOPPED),
        ResearchEndReason::TimeLimit => ("⊘ ", warn_color(), strings::TIME_LIMIT),
        ResearchEndReason::NoWebAccess => ("× ", err_color(), strings::NO_WEB_ACCESS),
        ResearchEndReason::Completed | ResearchEndReason::Failed => {
            ("× ", err_color(), strings::FAILED)
        }
    };
    let mut lines = headline(mark, color, &t!(title), run, width);
    lines.extend(question_lines(run, width));
    if let Some(message) = &end.message {
        lines.extend(text_lines(
            message,
            Style::default().fg(text_color()),
            width,
        ));
    }
    CardLines {
        lines,
        code_blocks: Vec::new(),
    }
}

fn finished_card(run: &ResearchRun, report: &Report, full: bool, width: usize) -> CardLines {
    let (title, body) = title_and_body(&report.text);
    let (lines, code_blocks) = if full {
        let rendered = render_markdown_wrapped(&report.text, width);
        let mut lines = rendered.lines;
        lines.push(RenderedLine::empty());
        (lines, rendered.code_blocks)
    } else {
        let mut lines = marked_lines(
            "✓ ",
            ok_color(),
            title,
            text_strong_style().add_modifier(Modifier::BOLD),
            width,
        );
        lines.extend(first_paragraph_lines(body, width));
        (lines, Vec::new())
    };
    CardLines {
        lines: lines
            .into_iter()
            .chain(result_summary(run, full, width))
            .collect(),
        code_blocks,
    }
}

pub(super) fn result_summary(
    run: &ResearchRun,
    below_whole_report: bool,
    width: usize,
) -> Vec<RenderedLine> {
    let ended_early = run.end.as_ref().and_then(|end| match end.reason {
        ResearchEndReason::TimeLimit => Some((strings::TIME_LIMIT, warn_style())),
        ResearchEndReason::Stopped => Some((strings::STOPPED, text_muted_style())),
        ResearchEndReason::Completed
        | ResearchEndReason::NoWebAccess
        | ResearchEndReason::Failed => None,
    });
    let counted = |state, label| {
        let count = run.citations_in_state(state);
        let all = run.citations().len();
        (count > 0).then(|| t!(label, count = count, all = all).into_owned())
    };
    let said_in_report = below_whole_report
        && run.citations_in_state(CitationState::NotChecked) == run.citations().len();
    let facts = [
        Some((source_count(run.cited_sources()), text_muted_style())),
        run.time_label().map(|time| (time, text_muted_style())),
        ended_early.map(|(label, style)| (t!(label).into_owned(), style)),
        counted(CitationState::NotSupported, strings::NOT_SUPPORTED)
            .map(|text| (text, warn_style())),
        counted(CitationState::NotChecked, strings::NOT_CHECKED)
            .filter(|_| !said_in_report)
            .map(|text| (text, text_muted_style())),
    ];
    fact_lines(EMPTY_MARK, Color::Reset, facts.into_iter().flatten(), width)
}

fn title_and_body(report: &str) -> (&str, &str) {
    let report = report.trim_start();
    match report.strip_prefix("# ") {
        Some(rest) => {
            let (title, body) = rest.split_once('\n').unwrap_or((rest, ""));
            (title.trim(), body)
        }
        None => ("", report),
    }
}

fn first_paragraph_lines(body: &str, width: usize) -> Vec<RenderedLine> {
    let is_note = |block: &str| block.starts_with('*') && block.ends_with('*');
    let paragraph = body
        .split("\n\n")
        .map(str::trim)
        .find(|block| !block.is_empty() && !block.starts_with('#') && !is_note(block))
        .unwrap_or_default();
    let width = width.saturating_sub(MORE_FOLLOWS.width());
    let mut lines = render_markdown_wrapped(paragraph, width).lines;
    if lines.len() > ROWS_OF_FIRST_PARAGRAPH {
        lines.truncate(ROWS_OF_FIRST_PARAGRAPH);
        if let Some(last) = lines.last_mut() {
            let style = Style::default().fg(text_faint_color());
            last.line.spans.push(Span::styled(MORE_FOLLOWS, style));
        }
    }
    lines
}

fn headline(
    mark: &str,
    color: Color,
    title: &str,
    run: &ResearchRun,
    width: usize,
) -> Vec<RenderedLine> {
    let pages = run.pages_with_passages();
    let facts = [run.time_label(), (pages > 0).then(|| source_count(pages))];
    let facts = facts
        .into_iter()
        .flatten()
        .map(|fact| (fact, text_muted_style()));
    let title = (
        title.to_owned(),
        text_strong_style().add_modifier(Modifier::BOLD),
    );
    fact_lines(mark, color, std::iter::once(title).chain(facts), width)
}
