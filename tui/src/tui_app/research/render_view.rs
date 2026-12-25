use acpc_core::research::LEAD_LABEL;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use rust_i18n::t;
use unicode_width::UnicodeWidthStr;

use super::card::{all_questions, result_summary};
use super::lines::{address_lines, plain_lines, text_lines};
use super::run_state::{Activity, ResearchRun};
use super::source_lines::source_lines;
use super::view::{ResearchPane, ResearchView, panes_of};
use crate::strings::{app, research as strings};
use crate::tui_app::markdown::render_markdown_wrapped;
use crate::tui_app::render::truncate_width;
use crate::tui_app::selection::expand_line_tabs;
use crate::tui_app::state::TuiState;
use crate::tui_app::text_sanitize::pad_display_width;
use crate::tui_app::theme::{
    accent_color, accent_style, filled_style, text_color, text_muted_style,
};
use crate::tui_app::ui_chrome::{
    HitMap, HitTarget, ScrollZone, render_screen_chrome, render_scrollbar,
};
use acpc_protocol::orchestration::ResearchActivityKind;

const WIDEST_TEXT: usize = 110;

type PaneLine = (Option<usize>, Line<'static>);

pub(crate) fn render_research_view(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &TuiState,
    view: &ResearchView,
    hit_map: &mut HitMap,
) {
    let Some(run) = state.streaming.research_runs.get(&view.turn_id) else {
        return;
    };
    let tabs = tab_labels(run);
    let spans = tab_spans(&tabs, view.pane);
    let hints = key_hints(state, view.pane);
    let title = t!(strings::TITLE);
    let body = render_screen_chrome(
        frame,
        area,
        &["acpc", title.as_ref()],
        spans,
        &hints,
        hit_map,
    );
    push_tab_targets(&tabs, area, hit_map);
    hit_map.push_scroll_zone(body, ScrollZone::OverlayList);
    let width = usize::from(body.width.saturating_sub(1)).max(12);
    let content = pane_lines(run, view, width);
    let total = content.len();
    let height = usize::from(body.height);
    let scroll = scroll_position(view, &content, height).min(total.saturating_sub(height));
    for (y, (source, line)) in (body.y..body.bottom()).zip(content.into_iter().skip(scroll)) {
        let row = Rect::new(body.x, y, body.width.saturating_sub(1), 1);
        if let Some(source) = source {
            hit_map.push_target(row, HitTarget::ResearchSource(source));
        }
        frame.render_widget(expand_line_tabs(line), row);
    }
    let dragging = state.viewport.active_scrollbar_drag == Some(ScrollZone::OverlayList);
    if let Some(bar) = render_scrollbar(frame, body, total, height, scroll, dragging) {
        hit_map.push_scrollbar(ScrollZone::OverlayList, bar);
    }
}

fn key_hints(
    state: &TuiState,
    pane: ResearchPane,
) -> Vec<(
    &'static str,
    std::borrow::Cow<'static, str>,
    Option<HitTarget>,
)> {
    let back = if state.overlay.pending_permissions.is_empty() {
        t!(app::HINT_BACK)
    } else {
        t!(app::APPROVAL_REQUIRED)
    };
    let rows = if pane == ResearchPane::Sources {
        vec![
            ("↑↓", t!(app::HINT_MOVE), None),
            ("Enter", t!(strings::HINT_PASSAGES), None),
        ]
    } else {
        vec![("↑↓", t!(app::HINT_SCROLL), None)]
    };
    [("Esc", back, Some(HitTarget::CloseOverlay))]
        .into_iter()
        .chain([("←→", t!(app::HINT_PANE), None)])
        .chain(rows)
        .collect()
}

fn tab_labels(run: &ResearchRun) -> Vec<(ResearchPane, String)> {
    panes_of(run)
        .iter()
        .map(|pane| {
            let label = match pane {
                ResearchPane::Report => t!(strings::PANE_REPORT).into_owned(),
                ResearchPane::Sources => {
                    t!(strings::PANE_SOURCES, count = run.sources().len()).into_owned()
                }
                ResearchPane::Activity => {
                    t!(strings::PANE_ACTIVITY, count = run.activity.len()).into_owned()
                }
            };
            (*pane, format!(" {label} "))
        })
        .collect()
}

fn tab_spans(tabs: &[(ResearchPane, String)], shown: ResearchPane) -> Vec<Span<'static>> {
    tabs.iter()
        .map(|(pane, label)| {
            let style = if *pane == shown {
                filled_style(accent_color()).add_modifier(Modifier::BOLD)
            } else {
                text_muted_style()
            };
            Span::styled(label.clone(), style)
        })
        .collect()
}

fn push_tab_targets(tabs: &[(ResearchPane, String)], area: Rect, hit_map: &mut HitMap) {
    let widths = tabs.iter().map(|(_, label)| label.width() as u16);
    let mut x = area
        .right()
        .saturating_sub(1)
        .saturating_sub(widths.sum::<u16>());
    for (pane, label) in tabs {
        let width = label.width() as u16;
        hit_map.push_target(
            Rect::new(x, area.y, width, 1),
            HitTarget::ResearchPane(*pane),
        );
        x += width;
    }
}

fn scroll_position(view: &ResearchView, content: &[PaneLine], height: usize) -> usize {
    let of_selected = |(source, _): &PaneLine| *source == Some(view.selected);
    let first = content.iter().position(of_selected);
    let last = content.iter().rposition(of_selected);
    match (first, last) {
        (Some(first), Some(last)) if view.follows_selection => {
            view.scroll.max(last.saturating_sub(height)).min(first)
        }
        _ => view.scroll,
    }
}

fn pane_lines(run: &ResearchRun, view: &ResearchView, width: usize) -> Vec<PaneLine> {
    let width = width.min(WIDEST_TEXT);
    let lines = match view.pane {
        ResearchPane::Sources if !run.passages.is_empty() => {
            return source_lines(run, view, width);
        }
        ResearchPane::Sources => note(&t!(strings::NO_SOURCE), width),
        ResearchPane::Report => report_lines(run, width),
        ResearchPane::Activity => activity_lines(run, width),
    };
    lines.into_iter().map(|line| (None, line)).collect()
}

fn note(text: &str, width: usize) -> Vec<Line<'static>> {
    plain_lines(text_lines(text, text_muted_style(), width))
}

fn report_lines(run: &ResearchRun, width: usize) -> Vec<Line<'static>> {
    let Some(report) = &run.report else {
        return Vec::new();
    };
    let checked_by = report.checked_by.as_ref().map(|agent| {
        let model = agent.model.iter().map(String::as_str);
        let agent: Vec<_> = std::iter::once(agent.harness.as_str())
            .chain(model)
            .collect();
        note(&t!(strings::CHECKED_BY, agent = agent.join("/")), width)
    });
    plain_lines(render_markdown_wrapped(&report.text, width).lines)
        .into_iter()
        .chain([Line::default()])
        .chain(plain_lines(result_summary(run, true, width)))
        .chain(checked_by.into_iter().flatten())
        .collect()
}

fn activity_lines(run: &ResearchRun, width: usize) -> Vec<Line<'static>> {
    let questions = plain_lines(all_questions(run, "", width));
    let gap = (!run.questions.is_empty()).then(Line::default);
    let widest_worker = run
        .activity
        .iter()
        .filter_map(|activity| activity.worker.as_deref())
        .map(UnicodeWidthStr::width)
        .max();
    let activity = if run.activity.is_empty() {
        note(&t!(strings::NO_ACTIVITY), width)
    } else {
        let column = widest_worker.map_or(0, |worker| worker.min(width / 3) + 2);
        run.activity
            .iter()
            .rev()
            .flat_map(|activity| activity_rows(activity, column, width))
            .collect()
    };
    questions.into_iter().chain(gap).chain(activity).collect()
}

fn activity_rows(activity: &Activity, column: usize, width: usize) -> Vec<Line<'static>> {
    let worker = activity.worker.as_deref().unwrap_or(LEAD_LABEL);
    let worker = truncate_width(worker, column.saturating_sub(2));
    let start = format!("  {}", pad_display_width(&worker, column));
    let (text, style) = match activity.kind {
        ResearchActivityKind::Page => (activity.text.clone(), accent_style()),
        ResearchActivityKind::Search => (
            t!(strings::SEARCH, query = activity.text.as_str()).into_owned(),
            Style::default().fg(text_color()),
        ),
    };
    address_lines(&start, &text, style, width)
}
