use crossterm::event::KeyCode;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use rust_i18n::t;

use crate::strings::app;
use crate::tui_app::line_focus::{ShownLines, mark_focused};
use crate::tui_app::markdown::{wrap_name, wrap_words};
use crate::tui_app::overlay_state::Overlay;
use crate::tui_app::render::tools::{ToolDisplay, tool_lines};
use crate::tui_app::render_transcript::push_line_targets;
use crate::tui_app::selection::{RenderedLine, expand_line_tabs};
use crate::tui_app::state::{RenderMetrics, TuiState};
use crate::tui_app::theme::{
    ThemeId, accent_style, active_theme, err_color, text_faint_color, text_muted_style, warn_color,
};
use crate::tui_app::ui_chrome::{HitTarget, ScrollZone, render_screen_chrome, render_scrollbar};
use crate::tui_app::worker_display::{
    join_nonempty, tier_label, worker_configuration, worker_mark, worker_needs_approval,
};
use crate::tui_app::worker_tree::{
    WorkerActivity, WorkerKey, WorkerMessage, WorkerNode, WorkerTextKind, worker_error_detail,
};

#[derive(PartialEq, Eq)]
struct InspectedVersion {
    worker: WorkerKey,
    transcript_version: u64,
    width: usize,
    theme: ThemeId,
}

pub(crate) struct InspectedWorker {
    version: InspectedVersion,
    header_height: usize,
    lines: Vec<RenderedLine>,
    height: usize,
}

impl InspectedWorker {
    pub(crate) fn shown_lines(&self, top: usize) -> ShownLines<'_> {
        ShownLines::new(&self.lines, top, self.height)
    }
}

pub(crate) fn render_worker_inspector(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &TuiState,
    metrics: &mut RenderMetrics,
) {
    let Some(Overlay::WorkerInspector {
        worker: worker_key,
        scroll,
        focused,
    }) = &state.overlay.overlay
    else {
        return;
    };
    let focused = focused.as_ref();
    let hit_map = &mut metrics.hit_map;
    let toggles = focused.map(|_| {
        let press = HitTarget::PressKey(KeyCode::Enter);
        ("Enter", t!(app::HINT_SHOW), Some(press))
    });
    let hints = [("↑↓", t!(app::HINT_MOVE), None)]
        .into_iter()
        .chain(toggles)
        .chain([("Esc", t!(app::HINT_BACK), Some(HitTarget::CloseOverlay))])
        .collect::<Vec<_>>();
    let node = state.streaming.workers.get(worker_key);
    let name = node.map_or_else(
        || t!(app::WORKERS_TITLE).into_owned(),
        |node| format!("{} · {}", tier_label(&node.tier), node.name),
    );
    let body = render_screen_chrome(frame, area, &["acpc", &name], Vec::new(), &hints, hit_map);
    hit_map.push_scroll_zone(body, ScrollZone::OverlayList);
    let width = body.width.max(24) as usize;
    let line_width = width.saturating_sub(1);
    let header = node.map_or_else(
        || {
            vec![Line::from(Span::styled(
                t!(app::WORKER_GONE),
                text_muted_style(),
            ))]
        },
        |node| inspector_header_lines(state, node, line_width),
    );
    let version = InspectedVersion {
        worker: worker_key.clone(),
        transcript_version: state.streaming.transcript_version,
        width: line_width,
        theme: active_theme(),
    };
    let known = metrics.inspected_worker.take();
    let known = known.filter(|known| known.version == version);
    let work = metrics
        .inspected_worker
        .insert(known.unwrap_or_else(|| InspectedWorker {
            version,
            header_height: 0,
            lines: node.map_or_default(|node| work_lines(state, node, line_width)),
            height: 0,
        }));
    let header: Vec<RenderedLine> = header.into_iter().map(unmarked).collect();
    let header_height = header.len();
    work.lines.splice(..work.header_height, header);
    work.header_height = header_height;
    work.height = body.height as usize;
    let total = work.lines.len();
    let shown = work.shown_lines(*scroll);
    let visible: Vec<RenderedLine> = shown
        .lines
        .iter()
        .skip(shown.top)
        .take(shown.height)
        .cloned()
        .collect();
    for (line, y) in visible.iter().zip(body.y..) {
        push_line_targets(hit_map, line, Rect::new(body.x, y, line_width as u16, 1));
    }
    let lines = visible
        .iter()
        .map(|line| expand_line_tabs(line.line.clone()))
        .collect();
    frame.render_widget(
        Paragraph::new(mark_focused(lines, &visible, focused)),
        Rect::new(body.x, body.y, body.width.saturating_sub(1), body.height),
    );
    if let Some(sb) = render_scrollbar(
        frame,
        body,
        total,
        shown.height,
        shown.top,
        state.viewport.active_scrollbar_drag == Some(ScrollZone::OverlayList),
    ) {
        hit_map.push_scrollbar(ScrollZone::OverlayList, sb);
    }
}

fn unmarked(line: Line<'static>) -> RenderedLine {
    RenderedLine {
        line,
        ..RenderedLine::empty()
    }
}

fn work_lines(state: &TuiState, node: &WorkerNode, width: usize) -> Vec<RenderedLine> {
    let mut lines = Vec::new();
    let error = worker_error_detail(node);
    if !error.is_empty() {
        push_notice(&mut lines, &error, width, "×", err_color());
    }
    if !node.warning.is_empty() {
        push_notice(&mut lines, &node.warning, width, "!", warn_color());
    }
    for message in &node.messages {
        push_message(&mut lines, node, message, &error, width);
    }
    let mut lines: Vec<RenderedLine> = lines.into_iter().map(unmarked).collect();
    push_live_activity(&mut lines, state, node, width);
    lines
}

fn inspector_header_lines(state: &TuiState, node: &WorkerNode, width: usize) -> Vec<Line<'static>> {
    let (glyph, color) = worker_mark(state, node);
    let in_state = Style::default().fg(color);
    let composition = vec![
        worker_configuration(node, state),
        node.usage.exact_context_label().unwrap_or_default(),
        node.usage.cost_label().unwrap_or_default(),
    ];
    let rows = [
        (
            glyph,
            state_label(state, node),
            in_state.add_modifier(Modifier::BOLD),
        ),
        ("", join_nonempty(composition), text_muted_style()),
        ("", node.cwd.clone(), text_muted_style()),
    ];
    rows.into_iter()
        .filter(|(_, text, _)| !text.is_empty())
        .flat_map(|(glyph, text, style)| {
            let indent = if glyph.is_empty() {
                String::new()
            } else {
                format!("{glyph} ")
            };
            wrap_name(&text, width.saturating_sub(4))
                .into_iter()
                .enumerate()
                .map(move |(index, row)| {
                    let start = if index == 0 { indent.as_str() } else { "" };
                    Line::from(Span::styled(format!("  {start}{row}"), style))
                })
                .collect::<Vec<_>>()
        })
        .collect()
}

fn state_label(state: &TuiState, node: &WorkerNode) -> String {
    let status = node.status.label().into_owned();
    let unusual_stop = node.status.unusual_stop(node.stop_reason.as_deref());
    let approval =
        worker_needs_approval(state, node).then(|| t!(app::APPROVAL_REQUIRED).into_owned());
    join_nonempty(
        [
            Some(status),
            approval,
            unusual_stop.map(str::to_owned),
            node.waits_for.clone(),
            Some(node.elapsed_label()),
            node.idle_label(),
        ]
        .into_iter()
        .flatten()
        .collect(),
    )
}

fn push_message(
    lines: &mut Vec<Line<'static>>,
    node: &WorkerNode,
    message: &WorkerMessage,
    shown_error: &str,
    width: usize,
) {
    if message.dispatched {
        push_section(lines, t!(app::SECTION_TASK).as_ref());
        push_wrapped(lines, &message.text, width, "  ");
        return;
    }
    let report = node.whole_report(&message.text).trim();
    let reason = shown_error
        .split_once(": ")
        .map_or(shown_error, |(_, reason)| reason);
    let report = match report.split_once(reason) {
        Some((before, rest)) if !before.contains('\n') => rest.trim(),
        _ => report,
    };
    if !report.is_empty() {
        push_section(lines, t!(app::SECTION_REPORT).as_ref());
        push_wrapped(lines, report, width, "  ");
    }
}

fn push_live_activity(
    lines: &mut Vec<RenderedLine>,
    state: &TuiState,
    node: &WorkerNode,
    width: usize,
) {
    let activity: Vec<&WorkerActivity> = node
        .activity
        .iter()
        .filter(|item| !is_shown_as_report(node, item))
        .collect();
    let mut start = Vec::new();
    if !activity.is_empty() {
        push_section(&mut start, t!(app::SECTION_ACTIVITY).as_ref());
    }
    if node.earlier_activity > 0 {
        let note = t!(app::EARLIER_NOT_SHOWN, count = node.earlier_activity);
        push_wrapped(&mut start, &note, width, "  ");
    }
    lines.extend(start.into_iter().map(unmarked));
    for item in activity {
        match item {
            WorkerActivity::Tool(call) => {
                lines.extend(tool_lines(call, ToolDisplay::of(state, call), width));
            }
            WorkerActivity::Text { kind, text, .. } => {
                lines.extend(text_lines(*kind, text, width).into_iter().map(unmarked));
            }
        }
    }
}

fn text_lines(kind: WorkerTextKind, text: &str, width: usize) -> Vec<Line<'static>> {
    let label = match kind {
        WorkerTextKind::Thought => Some(app::THINKING),
        WorkerTextKind::Plan => Some(app::PLAN),
        WorkerTextKind::Output => None,
    };
    let mut lines: Vec<_> = label
        .map(|label| Line::styled(format!("  {}", t!(label)), accent_style()))
        .into_iter()
        .collect();
    let indent = if label.is_some() { "    " } else { "  " };
    push_wrapped(&mut lines, text, width, indent);
    lines
}

fn is_shown_as_report(node: &WorkerNode, item: &WorkerActivity) -> bool {
    matches!(
        item,
        WorkerActivity::Text { kind: WorkerTextKind::Output, text, .. }
            if node.whole_report(&node.report).contains(text.trim())
    )
}

fn push_notice(
    lines: &mut Vec<Line<'static>>,
    text: &str,
    width: usize,
    glyph: &str,
    color: ratatui::style::Color,
) {
    let body_width = width.saturating_sub(4).max(12);
    let clean = crate::tui_app::text_sanitize::sanitize_terminal_text(text);
    for raw in clean.lines() {
        for (index, row) in wrap_words(raw, body_width).into_iter().enumerate() {
            let prefix = if index == 0 {
                format!("  {glyph} ")
            } else {
                "    ".to_owned()
            };
            lines.push(Line::from(vec![
                Span::styled(prefix, Style::default().fg(color)),
                Span::styled(row.text, Style::default().fg(color)),
            ]));
        }
    }
}

fn push_section(lines: &mut Vec<Line<'static>>, title: &str) {
    lines.push(Line::raw(""));
    lines.push(Line::from(Span::styled(
        title.to_owned(),
        accent_style().add_modifier(Modifier::BOLD),
    )));
}

fn push_wrapped(lines: &mut Vec<Line<'static>>, text: &str, width: usize, prefix: &str) {
    let body_width = width.saturating_sub(prefix.len()).max(12);
    for raw in text.lines() {
        for row in wrap_words(raw, body_width) {
            lines.push(Line::from(vec![
                Span::styled(prefix.to_owned(), Style::default().fg(text_faint_color())),
                Span::styled(row.text, text_muted_style()),
            ]));
        }
    }
}
