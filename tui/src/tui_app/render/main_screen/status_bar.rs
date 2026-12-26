use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use rust_i18n::t;
use unicode_width::UnicodeWidthStr;

use acpc_protocol::approval_mode::ApprovalPolicy;

use crate::remote_bridge::BridgeStatus;
use crate::strings::{app, bridge, forms};
use crate::tui_app::background::PendingOp;
use crate::tui_app::preference_actions::effective_mode_badge;
use crate::tui_app::render::popups::message_rows::MessageRows;
use crate::tui_app::render::{spinner_frame, truncate_width};
use crate::tui_app::state::{TuiState, WorkersFocus, on_one_line};
use crate::tui_app::text_sanitize::sanitize_single_line;
use crate::tui_app::theme::{
    accent_color, accent_style, err_color, ok_color, text_faint_color, text_muted_color,
    tool_color, warn_color,
};
use crate::tui_app::ui_chrome::{HitMap, HitTarget, toast_color};

const BETWEEN_BADGES: &str = "  ";
const HELP_COMMAND: &str = "/help";

struct StatusMessage {
    text: String,
    color: Color,
    passing: bool,
}

impl StatusMessage {
    fn new(text: impl Into<String>, color: Color) -> Self {
        Self {
            text: text.into(),
            color,
            passing: false,
        }
    }

    fn passing(self) -> Self {
        Self {
            passing: true,
            ..self
        }
    }
}

fn unscoped_pending_op(state: &TuiState) -> Option<&PendingOp> {
    let pending_op = state.notifications.pending_op.as_ref();
    let launch = state.notifications.launch.as_ref();
    launch.or_else(|| pending_op.filter(|op| !op.kind.uses_scoped_indicator()))
}

pub(crate) fn pending_op_status(state: &TuiState, op: &PendingOp) -> String {
    t!(
        app::OP_STATUS,
        spin = spinner_frame(state),
        label = op.label,
        secs = op.started_at.elapsed().as_secs()
    )
    .into_owned()
}

fn status_message(state: &TuiState) -> StatusMessage {
    if let Some(toast) = state.toast_beside_transcript() {
        return StatusMessage::new(toast.message.clone(), toast_color(toast.kind)).passing();
    }
    if let Some(error) = &state.notifications.storage_problem {
        let error = on_one_line(error);
        return StatusMessage::new(t!(app::HISTORY_NOT_SAVED_NOW, error = error), err_color());
    }
    if let Some(op) = unscoped_pending_op(state) {
        return StatusMessage::new(pending_op_status(state, op), accent_color()).passing();
    }
    if state.overlay.form_waits_for_the_user()
        && let Some(form) = state.overlay.pending_forms.first()
    {
        return StatusMessage::new(
            t!(
                forms::OPEN_HINT,
                message = sanitize_single_line(&form.message)
            ),
            warn_color(),
        );
    }
    if !state.notifications.notice.is_empty() {
        return StatusMessage::new(state.notifications.notice.clone(), text_muted_color());
    }
    if state.session.active_turn.is_some() {
        let waits = state.overlay.approvals.current().is_some();
        if waits && !state.session.cancelling_turn {
            return StatusMessage::new(t!(app::WAITING_FOR_YOU), warn_color());
        }
        let elapsed = state
            .session
            .turn_started_at
            .map_or_default(|start| format!("{}s", start.elapsed().as_secs()));
        let spin = spinner_frame(state);
        let progress = if state.session.cancelling_turn {
            t!(app::CANCELLING_TURN, spin = spin, elapsed = elapsed)
        } else {
            t!(app::WORKING, spin = spin, elapsed = elapsed)
        };
        return StatusMessage::new(progress, accent_color());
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

fn mode_badge(state: &TuiState, room: usize) -> StatusBadge {
    let (label, policy) = effective_mode_badge(state);
    let color = match policy {
        ApprovalPolicy::Bypass => err_color(),
        ApprovalPolicy::Auto => tool_color(),
        ApprovalPolicy::AllowEdits => warn_color(),
        ApprovalPolicy::Manual => text_faint_color(),
    };
    StatusBadge::new(
        truncate_width(&t!(app::MODE_BADGE, label = label), room),
        color,
        Some(HitTarget::StatusMode),
    )
}

fn pending_form_badge(state: &TuiState) -> Option<StatusBadge> {
    let shown_as_message =
        unscoped_pending_op(state).is_none() && state.toast_beside_transcript().is_none();
    if shown_as_message || !state.overlay.form_waits_for_the_user() {
        return None;
    }
    let count = state.overlay.pending_forms.len();
    let text = match count {
        1 => t!(forms::BADGE),
        _ => t!(forms::BADGE_MANY, count = count),
    };
    Some(StatusBadge::new(
        text,
        warn_color(),
        Some(HitTarget::StatusForm),
    ))
}

fn bridge_badge(state: &TuiState) -> Option<StatusBadge> {
    let status = state.notifications.bridge.as_ref()?;
    let text = match status {
        BridgeStatus::Connected => t!(bridge::BADGE),
        _ => t!(bridge::BADGE_WITH_STATE, state = status.label()),
    };
    Some(StatusBadge::new(text, bridge_status_color(status), None))
}

fn bridge_status_color(status: &BridgeStatus) -> Color {
    match status {
        BridgeStatus::Connected => ok_color(),
        BridgeStatus::Connecting | BridgeStatus::Reconnecting | BridgeStatus::Closed => {
            warn_color()
        }
        BridgeStatus::CannotConnect(_) | BridgeStatus::AuthFailed => err_color(),
    }
}

fn needed_badges(state: &TuiState, room: usize) -> Vec<StatusBadge> {
    let queued_prompts =
        state.session.waiting_prompts.len() + state.session.queued_launch_prompts.len();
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
    let counts = pending_form_badge(state)
        .into_iter()
        .chain(queued)
        .chain(workers)
        .collect::<Vec<_>>();
    let mode_room = room.saturating_sub(badges_width(&counts) + BETWEEN_BADGES.width());
    std::iter::once(mode_badge(state, mode_room))
        .chain(counts)
        .collect()
}

fn usage_badges(state: &TuiState) -> impl Iterator<Item = StatusBadge> {
    let usage = &state.notifications.usage;
    let context_color = if usage.context_is_nearly_full() {
        warn_color()
    } else {
        text_muted_color()
    };
    let context = usage
        .context_label()
        .map(|text| StatusBadge::new(text, context_color, None));
    let cost = usage
        .cost_label()
        .map(|text| StatusBadge::new(text, text_muted_color(), None));
    context.into_iter().chain(cost)
}

struct StatusRow<'a> {
    area: Rect,
    spans: Vec<Span<'static>>,
    used: usize,
    hit_map: &'a mut HitMap,
}

impl<'a> StatusRow<'a> {
    fn new(area: Rect, hit_map: &'a mut HitMap) -> Self {
        Self {
            area,
            spans: Vec::new(),
            used: 0,
            hit_map,
        }
    }

    fn room(&self) -> usize {
        usize::from(self.area.width).saturating_sub(self.used)
    }

    fn push_right(&mut self, text: &'static str, target: HitTarget) {
        let width = text.width();
        let offset = usize::from(self.area.width).saturating_sub(width + 1);
        self.spans
            .push(Span::raw(" ".repeat(offset.saturating_sub(self.used))));
        self.spans
            .push(Span::styled(text, Style::default().fg(text_faint_color())));
        self.hit_map.push_target(
            Rect::new(self.area.x + offset as u16, self.area.y, width as u16, 1),
            target,
        );
        self.used = offset + width;
    }

    fn push(&mut self, text: &str, style: Style, target: Option<HitTarget>) {
        let gap = if self.used == 0 {
            1
        } else {
            BETWEEN_BADGES.width()
        };
        let text = truncate_width(text, self.room().saturating_sub(gap));
        if text.is_empty() {
            return;
        }
        self.spans.push(Span::raw(" ".repeat(gap)));
        self.used += gap;
        let width = text.width();
        if let Some(target) = target {
            let x = self.area.x + self.used as u16;
            self.hit_map
                .push_target(Rect::new(x, self.area.y, width as u16, 1), target);
        }
        self.spans.push(Span::styled(text, style));
        self.used += width;
    }
}

fn badges_width(badges: &[StatusBadge]) -> usize {
    badges
        .iter()
        .map(|badge| BETWEEN_BADGES.width() + badge.text.width())
        .sum()
}

pub(super) fn render_status_bar(
    frame: &mut Frame<'_>,
    area: Rect,
    body_area: Rect,
    state: &TuiState,
    hit_map: &mut HitMap,
) {
    if area.width == 0 {
        return;
    }
    let message = status_message(state);
    let width = usize::from(area.width).saturating_sub(1);
    let kept_for_message = if message.passing {
        0
    } else {
        message.text.width().min(width / 3)
    };
    let needed = needed_badges(state, width.saturating_sub(kept_for_message));
    let message_room = width.saturating_sub(badges_width(&needed));
    let above = message.passing && message.text.width() > message_room;
    if above {
        MessageRows {
            text: &message.text,
            color: message.color,
            on_click: HitTarget::ToastDismiss,
        }
        .render_at_bottom(frame, body_area, hit_map);
    }
    let mut row = StatusRow::new(area, hit_map);
    if !above && !message.text.is_empty() {
        row.push(
            &truncate_width(&message.text, message_room),
            Style::default().fg(message.color),
            message.passing.then_some(HitTarget::ToastDismiss),
        );
    }
    for badge in needed {
        let focused = matches!(badge.target, Some(HitTarget::StatusWorkers))
            && state.streaming.workers_focus == WorkersFocus::Badge;
        let style = if focused {
            accent_style().add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(badge.color)
        };
        row.push(&badge.text, style, badge.target);
    }
    let help_width = BETWEEN_BADGES.width() + HELP_COMMAND.width() + 1;
    for badge in bridge_badge(state).into_iter().chain(usage_badges(state)) {
        if row.room() >= BETWEEN_BADGES.width() + badge.text.width() + help_width {
            row.push(&badge.text, Style::default().fg(badge.color), badge.target);
        }
    }
    if row.room() >= help_width {
        row.push_right(HELP_COMMAND, HitTarget::StatusHelp);
    }
    frame.render_widget(Paragraph::new(Line::from(row.spans)), area);
}
