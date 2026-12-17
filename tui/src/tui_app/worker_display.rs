use std::time::{Duration, Instant};

use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use unicode_width::UnicodeWidthStr;

use crate::tui_app::render::truncate_width;
use crate::tui_app::selection::RenderedLine;
use crate::tui_app::state::TuiState;
use crate::tui_app::theme::{
    accent_style, err_color, ok_color, text_faint_color, text_muted_color, text_muted_style,
    tool_color, warn_color,
};
use crate::tui_app::worker_tree::{
    WorkerKey, WorkerNode, WorkerStatus, first_nonempty_line, worker_tree_keys,
};

pub fn worker_status_color(status: WorkerStatus) -> ratatui::style::Color {
    match status {
        WorkerStatus::Running => tool_color(),
        WorkerStatus::Waiting => text_muted_color(),
        WorkerStatus::Done => ok_color(),
        WorkerStatus::Failed => err_color(),
        WorkerStatus::Cancelled => warn_color(),
    }
}

pub fn tier_label(tier: &str) -> String {
    let mut chars = tier.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => "Worker".to_owned(),
    }
}

pub fn active_actor_label(state: &TuiState) -> Option<String> {
    let harness = state.harness.trim();
    let model = state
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

pub fn worker_actor_label(node: &WorkerNode, state: &TuiState) -> String {
    let configured = state.orchestration.as_ref();
    let harness = node
        .harness_id
        .clone()
        .or_else(|| match node.tier.as_str() {
            "middle" => configured.and_then(|active| active.middle.clone()),
            _ => configured.map(|active| active.worker.clone()),
        });
    let model = node.model_id.clone().or_else(|| match node.tier.as_str() {
        "middle" => configured.and_then(|active| active.middle_model.clone()),
        _ => configured.and_then(|active| active.worker_model.clone()),
    });
    match (harness.as_deref(), model.as_deref()) {
        (Some(h), Some(m)) if !h.is_empty() && !m.is_empty() => format!("{h}/{m}"),
        (Some(h), _) if !h.is_empty() => h.to_owned(),
        (_, Some(m)) if !m.is_empty() => m.to_owned(),
        _ => String::new(),
    }
}

pub fn worker_configuration(node: &WorkerNode, state: &TuiState) -> String {
    let configured = state.orchestration.as_ref();
    let harness = node
        .harness_id
        .clone()
        .or_else(|| match node.tier.as_str() {
            "middle" => configured.and_then(|active| active.middle.clone()),
            _ => configured.map(|active| active.worker.clone()),
        });
    let model = node.model_id.clone().or_else(|| match node.tier.as_str() {
        "middle" => configured.and_then(|active| active.middle_model.clone()),
        _ => configured.and_then(|active| active.worker_model.clone()),
    });
    let harness = harness.unwrap_or_else(|| "default".to_owned());
    let model = model.unwrap_or_else(|| "default".to_owned());
    let effort = node.effort.as_deref().unwrap_or("default");
    format!("{harness}/{model}/{effort}")
}

pub fn worker_anchor_lines(state: &TuiState, session_id: &str, width: usize) -> Vec<RenderedLine> {
    let Some(node) = state
        .workers
        .values()
        .find(|worker| worker.session_id == session_id)
    else {
        return vec![RenderedLine::plain(
            Line::from(Span::styled("  ◌ worker unavailable", text_muted_style())),
            "worker unavailable".to_owned(),
            4,
            None,
        )];
    };
    let tier = tier_label(&node.tier);
    let actor = worker_actor_label(node, state);
    let mut parts = vec![format!("{tier} · {}", node.name)];
    if !actor.is_empty() {
        parts.push(actor);
    }
    let task = first_nonempty_line(&node.task);
    if !task.is_empty() {
        parts.push(task);
    }
    if node.tool_count == 1 {
        parts.push("1 tool".to_owned());
    } else if node.tool_count > 0 {
        parts.push(format!("{} tools", node.tool_count));
    }
    let elapsed = node.elapsed_label();
    if !elapsed.is_empty() {
        parts.push(elapsed);
    }
    parts.push(node.status.label().to_owned());
    let summary = parts.join(" · ");
    let color = worker_status_color(node.status);
    let mut lines = vec![
        RenderedLine::plain(
            Line::from(vec![
                Span::styled(
                    format!("  {} ", node.status.glyph()),
                    Style::default().fg(color).add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    truncate_width(&parts.join(" · "), width.saturating_sub(4).max(8)),
                    text_muted_style(),
                ),
            ]),
            summary.clone(),
            4,
            None,
        )
        .with_worker_session(session_id),
    ];
    let activity = if worker_needs_approval(state, node) {
        "approval required".to_owned()
    } else if node.status == WorkerStatus::Failed || node.status == WorkerStatus::Cancelled {
        first_nonempty_line(&node.report)
    } else {
        node.latest_activity_label()
    };
    if !activity.is_empty() && width >= 24 {
        let detail = truncate_width(&activity, width.saturating_sub(7).max(8));
        lines.push(
            RenderedLine::plain(
                Line::from(vec![
                    Span::styled("    ↳ ", Style::default().fg(text_faint_color())),
                    Span::styled(detail.clone(), accent_style()),
                ]),
                activity,
                6,
                None,
            )
            .with_worker_session(session_id),
        );
    }
    lines
}

pub fn worker_needs_approval(state: &TuiState, node: &WorkerNode) -> bool {
    state.pending_permissions.iter().any(|card| {
        card.origin
            .as_deref()
            .is_some_and(|origin| origin.contains(&node.name) || origin.contains(&node.session_id))
    })
}

pub fn worker_attention_rank(state: &TuiState, node: &WorkerNode) -> usize {
    if worker_needs_approval(state, node) {
        0
    } else {
        node.status.attention_rank() + 1
    }
}

pub fn compact_label(text: &str, width: usize) -> String {
    let normalized = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if normalized.width() <= width {
        normalized
    } else {
        truncate_width(&normalized, width)
    }
}

impl TuiState {
    pub fn toggle_workers_pane(&mut self) {
        self.show_workers_pane = !self.show_workers_pane;
        self.workers_auto = false;
        if !self.show_workers_pane {
            self.workers_focused = false;
        }
    }

    pub fn toggle_workers_focus(&mut self) {
        self.show_workers_pane = true;
        self.workers_focused = !self.workers_focused;
        if self.workers_focused {
            let _ = self.selected_worker_key();
        }
    }

    pub fn worker_key_for_session(&self, session_id: &str) -> Option<WorkerKey> {
        self.workers
            .values()
            .find(|w| w.session_id == session_id)
            .map(WorkerNode::key)
    }

    pub fn worker_tree_keys(&self) -> Vec<WorkerKey> {
        let root = self
            .logical_session_id
            .map(|id| id.to_string())
            .unwrap_or_default();
        worker_tree_keys(&self.workers, &root)
    }

    pub fn move_worker_selection(&mut self, delta: isize) {
        let keys = self.worker_tree_keys();
        if keys.is_empty() {
            self.worker_selected = None;
            return;
        }
        let current = self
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
        self.worker_selected = keys.get(next).cloned();
    }

    pub fn selected_worker_key(&mut self) -> Option<WorkerKey> {
        let keys = self.worker_tree_keys();
        if keys.is_empty() {
            self.worker_selected = None;
            return None;
        }
        if self
            .worker_selected
            .as_ref()
            .is_none_or(|s| !keys.contains(s))
        {
            self.worker_selected = keys.first().cloned();
        }
        self.worker_selected.clone()
    }

    pub fn workers_all_terminal(&self) -> bool {
        !self.workers.is_empty() && self.workers.values().all(|w| w.status.terminal())
    }

    pub fn note_worker_terminal_state(&mut self) {
        if self.workers_all_terminal() {
            self.workers_idle_since.get_or_insert_with(Instant::now);
        } else {
            self.workers_idle_since = None;
        }
    }

    pub fn prune_workers_retention(&mut self) -> bool {
        if self.workers_auto
            && !self.workers_focused
            && self.show_workers_pane
            && self
                .workers_idle_since
                .is_some_and(|s| s.elapsed() >= Duration::from_secs(8))
        {
            self.show_workers_pane = false;
            self.workers_auto = false;
            return true;
        }
        false
    }
}
