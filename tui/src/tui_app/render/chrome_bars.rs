use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use rust_i18n::t;
use unicode_width::UnicodeWidthStr;

use acpc_protocol::approval_mode::ApprovalPolicy;

use super::core::{
    compact_endpoint, configured_tier_effort, configured_tier_model, harness_default_model,
    spinner_frame, truncate_width,
};
use crate::remote_bridge::BridgeStatus;
use crate::strings::{app, bridge};
use crate::tui_app::background::PendingOp;
use crate::tui_app::preference_actions::effective_mode_badge;
use crate::tui_app::state::{TuiState, WorkersFocus};
use crate::tui_app::theme::{
    accent_color, accent_style, err_color, ok_color, text_faint_color, text_muted_color,
    text_muted_style, text_strong_style, tool_color, warn_color,
};
use crate::tui_app::ui_chrome::{HitMap, HitTarget, toast_color};

pub(super) fn compact_topology_label(state: &TuiState) -> Option<String> {
    let settings = state
        .session
        .cached_setup
        .as_ref()
        .map(|snapshot| &snapshot.settings);
    let lead_harness = if state.session.harness.is_empty() {
        settings.and_then(|settings| settings.lead_harness.as_deref())?
    } else {
        state.session.harness.as_str()
    };
    if lead_harness.is_empty() {
        return None;
    }
    let active_lead_model = state.session.controls.current_model.as_deref();
    let configured_lead_model = configured_tier_model(
        state,
        acpc_protocol::orchestration::Tier::Lead,
        lead_harness,
        None,
    );
    let mut lead_model = configured_tier_model(
        state,
        acpc_protocol::orchestration::Tier::Lead,
        lead_harness,
        active_lead_model,
    );
    if configured_lead_model.is_none()
        && active_lead_model.is_some()
        && active_lead_model == harness_default_model(state, lead_harness)
    {
        lead_model = None;
    }
    let current_effort = state
        .session
        .controls
        .thought_level_option()
        .and_then(|option| option.current_value_str())
        .filter(|effort| !effort.is_empty());
    let baseline_effort = state
        .session
        .cached_setup
        .as_ref()
        .and_then(|snapshot| snapshot.harness_current_effort.get(lead_harness))
        .map(String::as_str);
    let live_effort = current_effort.filter(|effort| baseline_effort != Some(*effort));
    let lead_effort = live_effort.or_else(|| {
        configured_tier_effort(
            state,
            acpc_protocol::orchestration::Tier::Lead,
            lead_harness,
        )
    });
    let mut parts = vec![compact_endpoint(lead_harness, lead_model, lead_effort)];

    let active = state.session.orchestration.as_ref();
    let mut middle_harness = active.and_then(|active| active.middle.as_deref());
    let mut worker_harness = active.map(|active| active.worker.as_str());
    if worker_harness.is_none()
        && let Some(settings) = settings
    {
        if settings.tier_mode != acpc_core::TierMode::Solo {
            worker_harness = settings
                .worker_harness
                .as_deref()
                .filter(|harness| !harness.is_empty());
        }
        if settings.tier_mode == acpc_core::TierMode::ThreeTier {
            middle_harness = settings
                .middle_harness
                .as_deref()
                .filter(|harness| !harness.is_empty());
        }
    }

    if let Some(harness) = middle_harness {
        let active_model = active.and_then(|active| active.middle_model.as_deref());
        let model = configured_tier_model(
            state,
            acpc_protocol::orchestration::Tier::Middle,
            harness,
            active_model,
        );
        let effort =
            configured_tier_effort(state, acpc_protocol::orchestration::Tier::Middle, harness);
        parts.push(compact_endpoint(harness, model, effort));
    }
    if let Some(harness) = worker_harness {
        let active_model = active.and_then(|active| active.worker_model.as_deref());
        let model = configured_tier_model(
            state,
            acpc_protocol::orchestration::Tier::Worker,
            harness,
            active_model,
        );
        let effort =
            configured_tier_effort(state, acpc_protocol::orchestration::Tier::Worker, harness);
        parts.push(compact_endpoint(harness, model, effort));
    }
    Some(parts.join("→"))
}

pub(super) fn render_header(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &TuiState,
    hit_map: &mut HitMap,
) {
    let model = state
        .session
        .controls
        .current_model
        .as_deref()
        .unwrap_or("default");
    let harness = if state.session.harness.is_empty() {
        t!(app::NO_HARNESS).into_owned()
    } else {
        state.session.harness.clone()
    };
    let mut right = format!("{harness}/{model}");
    let harness_w = harness.width() as u16;
    let model_w = model.width() as u16;
    let effort = state
        .session
        .controls
        .thought_level_option()
        .and_then(|option| option.current_value_str().map(str::to_owned))
        .filter(|level| !level.is_empty())
        .map(|level| format!(" · {level}"));
    if let Some(text) = &effort {
        right.push_str(text);
    }

    let width = area.width as usize;
    let mut right_w = right.width();
    let min_left = 10usize;
    let max_right = width.saturating_sub(min_left + 2);
    if right_w > max_right
        && let Some(text) = &effort
    {
        right = right.replacen(text, "", 1);
        right_w = right.width();
    }
    let right_render = truncate_width(&right, max_right);
    let right_render_w = right_render.width();
    let left_width = width
        .saturating_sub(right_render_w + 2)
        .max(min_left.min(width));
    let workspace = truncate_width(
        &state.session.local_cwd.display().to_string(),
        left_width.saturating_sub(8),
    );

    let mut spans = vec![Span::styled(
        format!(" acpc · {workspace}"),
        text_strong_style().add_modifier(Modifier::BOLD),
    )];
    let left_w = workspace.width() + 8;
    if width > left_w + right_render_w {
        spans.push(Span::raw(" ".repeat(width - left_w - right_render_w)));
    }
    spans.push(Span::styled(right_render, text_muted_style()));

    if right_w == right.width() && right_w <= max_right {
        let right_x = area.x + width.saturating_sub(right_w) as u16;
        hit_map.push_target(
            Rect::new(right_x, area.y, harness_w, 1),
            HitTarget::StatusHarnesses,
        );
        hit_map.push_target(
            Rect::new(right_x + harness_w + 1, area.y, model_w, 1),
            HitTarget::StatusModel,
        );
    }
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}

struct StatusMessage {
    text: String,
    color: Color,
    dismissible: bool,
}

impl StatusMessage {
    fn new(text: impl Into<String>, color: Color) -> Self {
        Self {
            text: text.into(),
            color,
            dismissible: false,
        }
    }
}

fn unscoped_pending_op(state: &TuiState) -> Option<&PendingOp> {
    state
        .notifications
        .pending_op
        .as_ref()
        .filter(|op| !op.kind.uses_scoped_indicator())
}

fn status_message(state: &TuiState) -> StatusMessage {
    if let Some(op) = unscoped_pending_op(state) {
        let secs = op.started_at.elapsed().as_secs();
        return StatusMessage::new(
            t!(
                app::OP_STATUS,
                spin = spinner_frame(state),
                label = op.label,
                secs = secs
            ),
            accent_color(),
        );
    }
    if let Some(toast) = &state.notifications.toast {
        return StatusMessage {
            text: toast.message.clone(),
            color: toast_color(toast.kind),
            dismissible: true,
        };
    }
    if let Some(form) = state.overlay.pending_forms.first() {
        return StatusMessage::new(
            t!(app::FORM_OPEN_HINT, message = form.message),
            warn_color(),
        );
    }
    if !state.notifications.notice.is_empty() {
        return StatusMessage::new(state.notifications.notice.clone(), text_muted_color());
    }
    if state.session.active_turn.is_some() {
        let elapsed = state
            .session
            .turn_started_at
            .map_or_default(|start| format!("{}s", start.elapsed().as_secs()));
        return StatusMessage::new(
            t!(app::WORKING, spin = spinner_frame(state), elapsed = elapsed),
            accent_color(),
        );
    }
    StatusMessage::new(String::new(), text_faint_color())
}

struct StatusBadge {
    text: String,
    color: Color,
    target: Option<HitTarget>,
}

impl StatusBadge {
    fn new(text: impl Into<String>, color: Color, target: Option<HitTarget>) -> Self {
        Self {
            text: text.into(),
            color,
            target,
        }
    }
}

fn mode_badge(state: &TuiState) -> StatusBadge {
    let (label, policy) = effective_mode_badge(state);
    let color = match policy {
        ApprovalPolicy::Bypass => err_color(),
        ApprovalPolicy::Auto => tool_color(),
        ApprovalPolicy::AllowEdits => warn_color(),
        ApprovalPolicy::Manual => text_faint_color(),
    };
    StatusBadge::new(
        t!(app::MODE_BADGE, label = label),
        color,
        Some(HitTarget::StatusMode),
    )
}

fn pending_form_badge(state: &TuiState) -> Option<StatusBadge> {
    let shown_as_message =
        unscoped_pending_op(state).is_none() && state.notifications.toast.is_none();
    let count = state.overlay.pending_forms.len();
    (count > 0 && !shown_as_message).then(|| {
        StatusBadge::new(
            t!(app::FORM_BADGE, count = count),
            warn_color(),
            Some(HitTarget::StatusForm),
        )
    })
}

fn bridge_badge(state: &TuiState) -> Option<StatusBadge> {
    let status = state.notifications.bridge.as_ref()?;
    let text = match status {
        BridgeStatus::Connected => t!(bridge::BADGE),
        _ => t!(bridge::BADGE_WITH_STATE, state = status.label()),
    };
    Some(StatusBadge::new(text, bridge_status_color(status), None))
}

pub(crate) fn bridge_status_color(status: &BridgeStatus) -> Color {
    match status {
        BridgeStatus::Connected => ok_color(),
        BridgeStatus::Connecting | BridgeStatus::Reconnecting | BridgeStatus::Closed => {
            warn_color()
        }
        BridgeStatus::CannotConnect(_) | BridgeStatus::AuthFailed => err_color(),
    }
}

fn status_badges(state: &TuiState) -> Vec<StatusBadge> {
    let topology = compact_topology_label(state)
        .map(|label| StatusBadge::new(label, accent_color(), Some(HitTarget::StatusFusion)));
    let queued_prompts = state.session.queued_count + state.session.queued_launch_prompts.len();
    let queued = (queued_prompts > 0).then(|| {
        StatusBadge::new(
            t!(app::QUEUED_BADGE, count = queued_prompts),
            warn_color(),
            None,
        )
    });
    let workers = state.workers_pane_visible().then(|| {
        StatusBadge::new(
            t!(app::WORKERS_BADGE, count = state.streaming.workers.len()),
            tool_color(),
            Some(HitTarget::StatusWorkers),
        )
    });
    let usage_summary = &state.notifications.usage_summary;
    let usage = (!usage_summary.is_empty())
        .then(|| StatusBadge::new(usage_summary.clone(), text_muted_color(), None));
    std::iter::once(mode_badge(state))
        .chain(topology)
        .chain(pending_form_badge(state))
        .chain(queued)
        .chain(workers)
        .chain(bridge_badge(state))
        .chain(usage)
        .collect()
}

struct StatusRow<'a> {
    area: Rect,
    content_width: usize,
    spans: Vec<Span<'static>>,
    used: usize,
    has_content: bool,
    hit_map: &'a mut HitMap,
}

impl StatusRow<'_> {
    fn push_target(&mut self, width: usize, target: HitTarget) {
        let x = self.area.x + self.used as u16;
        self.hit_map
            .push_target(Rect::new(x, self.area.y, width as u16, 1), target);
    }

    fn push_message(&mut self, message: &StatusMessage) {
        let text = truncate_width(&message.text, self.content_width.saturating_sub(1));
        if text.is_empty() {
            return;
        }
        let width = text.width();
        self.spans
            .push(Span::styled(text, Style::default().fg(message.color)));
        if message.dismissible {
            self.push_target(width, HitTarget::ToastDismiss);
        }
        self.used += width;
        self.has_content = true;
    }

    fn push_badge(&mut self, badge: StatusBadge, focused: bool) {
        let width = badge.text.width();
        let gap = if self.has_content { 2 } else { 0 };
        if self.used + width + gap > self.content_width {
            return;
        }
        if gap > 0 {
            self.spans.push(Span::raw("  "));
            self.used += gap;
        }
        let style = if focused {
            accent_style().add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(badge.color)
        };
        self.spans.push(Span::styled(badge.text, style));
        if let Some(target) = badge.target {
            self.push_target(width, target);
        }
        self.used += width;
        self.has_content = true;
    }
}

pub(super) fn render_status_bar(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &TuiState,
    hit_map: &mut HitMap,
) {
    if area.width == 0 {
        return;
    }
    let width = area.width as usize;
    let help_text = " /help ";
    let help_width = help_text.width();
    let mut row = StatusRow {
        area,
        content_width: width.saturating_sub(help_width + 1),
        spans: vec![Span::raw(" ")],
        used: 1,
        has_content: false,
        hit_map,
    };
    row.push_message(&status_message(state));
    for badge in status_badges(state) {
        let focused = matches!(badge.target, Some(HitTarget::StatusWorkers))
            && state.streaming.workers_focus == WorkersFocus::Badge;
        row.push_badge(badge, focused);
    }
    let StatusRow {
        mut spans, used, ..
    } = row;

    let help_offset = width.saturating_sub(help_width);
    if used < help_offset {
        spans.push(Span::raw(" ".repeat(help_offset - used)));
    }
    hit_map.push_target(
        Rect::new(area.x + help_offset as u16, area.y, help_width as u16, 1),
        HitTarget::StatusHelp,
    );
    spans.push(Span::styled(
        help_text,
        Style::default().fg(text_faint_color()),
    ));
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}
