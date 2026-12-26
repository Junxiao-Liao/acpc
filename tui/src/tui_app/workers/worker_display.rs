use acpc_core::TierCandidate;
use acpc_protocol::approvals::PermissionCard;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use unicode_width::UnicodeWidthStr;

use rust_i18n::t;

use crate::strings::app;
use crate::tui_app::markdown::wrap_words;
use crate::tui_app::render::truncate_width;
use crate::tui_app::selection::RenderedLine;
use crate::tui_app::state::TuiState;
use crate::tui_app::theme::{
    accent_style, err_color, ok_color, text_faint_color, text_muted_color, text_muted_style,
    tool_color, warn_color,
};
use crate::tui_app::worker_tree::{
    WorkerKey, WorkerNode, first_nonempty_line, worker_error_detail, worker_tree_keys,
};
use crate::worker_status::WorkerStatus;

fn worker_status_color(status: WorkerStatus) -> Color {
    match status {
        WorkerStatus::Running => tool_color(),
        WorkerStatus::Queued | WorkerStatus::Waiting | WorkerStatus::Cancelled => {
            text_muted_color()
        }
        WorkerStatus::Done => ok_color(),
        WorkerStatus::Failed => err_color(),
    }
}

pub(crate) fn worker_mark(state: &TuiState, node: &WorkerNode) -> (&'static str, Color) {
    if worker_needs_approval(state, node) {
        ("!", warn_color())
    } else {
        (node.status.glyph(), worker_status_color(node.status))
    }
}

pub(crate) fn tier_label(tier: &str) -> String {
    let mut chars = tier.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => t!(app::TIER_FALLBACK).into_owned(),
    }
}

pub(crate) fn active_actor_label(state: &TuiState) -> Option<String> {
    let harness = state.session.harness.trim();
    let model = state
        .session
        .controls
        .current_model
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    match (harness.is_empty(), model) {
        (false, Some(model)) => Some(format!("{harness}/{model}")),
        (false, None) => Some(harness.to_owned()),
        (true, Some(model)) => Some(model.to_owned()),
        (true, None) => None,
    }
}

fn sole_configured_candidate<'a>(
    node: &WorkerNode,
    state: &'a TuiState,
) -> Option<&'a TierCandidate> {
    let active = state.session.orchestration.as_ref()?;
    let candidates = match node.tier.as_str() {
        "middle" => &active.middle,
        _ => &active.worker,
    };
    match candidates.as_slice() {
        [sole] => Some(sole),
        _ => None,
    }
}

fn worker_composition(node: &WorkerNode, state: &TuiState) -> (Option<String>, Option<String>) {
    let configured = sole_configured_candidate(node, state);
    let harness = node
        .harness_id
        .clone()
        .or_else(|| configured.map(|candidate| candidate.harness_id.clone()));
    let model = node
        .model_id
        .clone()
        .or_else(|| configured.and_then(|candidate| candidate.model_id.clone()));
    (harness, model)
}

pub(crate) fn worker_actor_label(node: &WorkerNode, state: &TuiState) -> String {
    let (harness, model) = worker_composition(node, state);
    match (harness.as_deref(), model.as_deref()) {
        (Some(h), Some(m)) if !h.is_empty() && !m.is_empty() => format!("{h}/{m}"),
        (Some(h), _) if !h.is_empty() => h.to_owned(),
        (_, Some(m)) if !m.is_empty() => m.to_owned(),
        _ => String::new(),
    }
}

pub(crate) fn worker_configuration(node: &WorkerNode, state: &TuiState) -> String {
    let (harness, model) = worker_composition(node, state);
    let mut segments = Vec::new();
    if let Some(harness) = harness.filter(|value| !value.is_empty()) {
        segments.push(harness);
    }
    if let Some(model) = model.filter(|value| !value.is_empty() && value != "default") {
        segments.push(model);
    }
    if let Some(effort) = node
        .effort
        .as_deref()
        .filter(|value| !value.is_empty() && *value != "default")
    {
        segments.push(effort.to_owned());
    }
    if segments.is_empty() {
        t!(app::CONFIG_AUTO).into_owned()
    } else {
        segments.join("/")
    }
}

pub(crate) fn worker_anchor_lines(
    state: &TuiState,
    session_id: &str,
    width: usize,
) -> Vec<RenderedLine> {
    let Some(node) = state
        .streaming
        .workers
        .values()
        .find(|worker| worker.session_id == session_id)
    else {
        let unavailable = t!(app::WORKER_UNAVAILABLE);
        return vec![RenderedLine::plain(
            Line::from(Span::styled(
                format!("  ◌ {unavailable}"),
                text_muted_style(),
            )),
            unavailable.into_owned(),
            4,
            None,
        )];
    };
    let (glyph, color) = worker_mark(state, node);
    let glyph_style = Style::default().fg(color).add_modifier(Modifier::BOLD);
    let summary_width = width.saturating_sub(4).max(8);
    let summary = worker_anchor_summary(state, node, summary_width);
    let mut lines: Vec<RenderedLine> = wrap_words(&summary, summary_width)
        .into_iter()
        .enumerate()
        .map(|(index, row)| {
            let gutter = if index == 0 {
                format!("  {glyph} ")
            } else {
                "    ".to_owned()
            };
            RenderedLine::plain(
                Line::from(vec![
                    Span::styled(gutter, glyph_style),
                    Span::styled(row.text.clone(), text_muted_style()),
                ]),
                row.text,
                4,
                row.join_with_previous,
            )
            .with_worker_session(session_id)
        })
        .collect();
    let activity = worker_anchor_activity(state, node);
    if !activity.is_empty() && width >= 24 {
        let detail = truncate_width(&activity, width.saturating_sub(7).max(8));
        lines.push(
            RenderedLine::plain(
                Line::from(vec![
                    Span::styled("    ↳ ", Style::default().fg(text_faint_color())),
                    Span::styled(
                        detail.clone(),
                        if worker_needs_approval(state, node) {
                            glyph_style
                        } else {
                            accent_style()
                        },
                    ),
                ]),
                detail,
                6,
                None,
            )
            .with_worker_session(session_id),
        );
    }
    lines
}

fn worker_anchor_summary(state: &TuiState, node: &WorkerNode, width: usize) -> String {
    let title = format!("{} · {}", tier_label(&node.tier), node.name);
    let status = node.status.label().into_owned();
    if let Some(reason) = worker_failure_reason(node) {
        return join_nonempty(vec![title, status, node.elapsed_label(), reason]);
    }
    let progress = join_nonempty(vec![
        truncate_width(&first_nonempty_line(&node.task), width),
        tool_count_label(node.tool_count),
        node.elapsed_label(),
        status,
    ]);
    let with_model = join_nonempty(vec![
        title.clone(),
        worker_actor_label(node, state),
        progress.clone(),
    ]);
    if with_model.width() <= width {
        with_model
    } else {
        join_nonempty(vec![title, progress])
    }
}

fn worker_anchor_activity(state: &TuiState, node: &WorkerNode) -> String {
    if worker_needs_approval(state, node) {
        return t!(app::APPROVAL_REQUIRED).into_owned();
    }
    match worker_failure_reason(node) {
        Some(_) => join_nonempty(vec![
            first_nonempty_line(&node.task),
            worker_actor_label(node, state),
        ]),
        None if node.status.terminal() => String::new(),
        None => Some(node.latest_activity_label())
            .filter(|activity| *activity != first_nonempty_line(&node.task))
            .unwrap_or_default(),
    }
}

fn worker_failure_reason(node: &WorkerNode) -> Option<String> {
    if node.status != WorkerStatus::Failed {
        return None;
    }
    [worker_error_detail(node), node.report.clone()]
        .iter()
        .map(|text| first_nonempty_line(text))
        .find(|line| !line.is_empty())
}

fn tool_count_label(count: usize) -> String {
    match count {
        0 => String::new(),
        1 => t!(app::ONE_TOOL).into_owned(),
        _ => t!(app::N_TOOLS, count = count).into_owned(),
    }
}

pub(crate) fn join_nonempty(parts: Vec<String>) -> String {
    parts
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
}

pub(crate) fn worker_needs_approval(state: &TuiState, node: &WorkerNode) -> bool {
    state
        .overlay
        .approvals
        .cards
        .iter()
        .any(|card| is_asked_by(card, node))
}

pub(crate) fn is_asked_by(card: &PermissionCard, node: &WorkerNode) -> bool {
    card.origin.as_deref().is_some_and(|origin| {
        origin
            .split(" · ")
            .any(|part| part == node.name || part == node.session_id)
    })
}

pub(crate) fn compact_label(text: &str, width: usize) -> String {
    let normalized = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if normalized.width() <= width {
        normalized
    } else {
        truncate_width(&normalized, width)
    }
}

impl TuiState {
    pub(crate) fn delegates_work(&self) -> bool {
        let mut workers = self.streaming.workers.values();
        self.session.orchestration.is_some()
            || workers.any(|worker| !self.is_research_agent(&worker.session_id))
    }

    pub(crate) fn workers_pane_visible(&self) -> bool {
        let shows_workers = self.delegates_work() || self.research_is_active();
        shows_workers && !self.streaming.workers.is_empty()
    }

    pub(crate) fn focus_workers_badge(&mut self) {
        if self.workers_pane_visible() {
            self.streaming.workers_focus = crate::tui_app::state::WorkersFocus::Badge;
        }
    }

    pub(crate) fn focus_workers_list(&mut self) {
        if !self.workers_pane_visible() {
            return;
        }
        self.streaming.workers_focus = crate::tui_app::state::WorkersFocus::List;
        let _ = self.selected_worker_key();
    }

    pub(crate) fn focus_composer(&mut self) {
        self.unfocus_workers();
        if self.streaming.focused_transcript_item.take().is_some() {
            self.bump_transcript();
        }
    }

    pub(crate) fn unfocus_workers(&mut self) {
        self.streaming.workers_focus = crate::tui_app::state::WorkersFocus::None;
    }

    pub(crate) fn toggle_workers_focus(&mut self) {
        if !self.workers_pane_visible() {
            return;
        }
        if self.streaming.workers_focus == crate::tui_app::state::WorkersFocus::None {
            self.focus_workers_list();
        } else {
            self.unfocus_workers();
        }
    }

    pub(crate) fn worker_key_for_session(&self, session_id: &str) -> Option<WorkerKey> {
        self.streaming
            .workers
            .values()
            .find(|w| w.session_id == session_id)
            .map(WorkerNode::key)
    }

    pub(crate) fn workers_in_start_order(&self) -> Vec<WorkerKey> {
        worker_tree_keys(&self.streaming.workers, &self.root_scope(), |_| 0)
    }

    pub(crate) fn workers_by_urgency(&self) -> Vec<WorkerKey> {
        worker_tree_keys(
            &self.streaming.workers,
            &self.root_scope(),
            |node| match node.status {
                _ if worker_needs_approval(self, node) => 0,
                WorkerStatus::Running => 1,
                WorkerStatus::Queued => 2,
                WorkerStatus::Waiting => 3,
                WorkerStatus::Failed => 4,
                WorkerStatus::Cancelled => 5,
                WorkerStatus::Done => 6,
            },
        )
    }

    fn root_scope(&self) -> String {
        self.session
            .logical_session_id
            .map_or_default(|id| id.to_string())
    }

    pub(crate) fn move_worker_selection(&mut self, delta: isize) {
        let keys = self.workers_by_urgency();
        if keys.is_empty() {
            self.streaming.worker_selected = None;
            return;
        }
        let current = self
            .streaming
            .worker_selected
            .as_ref()
            .and_then(|s| keys.iter().position(|k| k == s));
        let next = match current {
            Some(index) => index
                .saturating_add_signed(delta)
                .min(keys.len().saturating_sub(1)),
            None if delta < 0 => keys.len().saturating_sub(1),
            None => 0,
        };
        self.streaming.worker_selected = keys.get(next).cloned();
    }

    pub(crate) fn selected_worker_key(&mut self) -> Option<WorkerKey> {
        let keys = self.workers_by_urgency();
        if keys.is_empty() {
            self.streaming.worker_selected = None;
            return None;
        }
        if self
            .streaming
            .worker_selected
            .as_ref()
            .is_none_or(|s| !keys.contains(s))
        {
            self.streaming.worker_selected = keys.first().cloned();
        }
        self.streaming.worker_selected.clone()
    }
}
