use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Clear, Paragraph};
use rust_i18n::t;
use unicode_width::UnicodeWidthStr;

use acpc_protocol::approval_mode::ApprovalPolicy;

use crate::remote_bridge::BridgeStatus;
use crate::strings::{app, bridge, forms};
use crate::tui_app::background::PendingOp;
use crate::tui_app::markdown::wrap_words;
use crate::tui_app::preference_actions::effective_mode_badge;
use crate::tui_app::render::{spinner_frame, truncate_width};
use crate::tui_app::state::{TuiState, WorkersFocus};
use crate::tui_app::text_sanitize::sanitize_single_line;
use crate::tui_app::theme::{
    accent_color, accent_style, err_color, ok_color, surface_bg, text_faint_color,
    text_muted_color, tool_color, warn_color,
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

pub(crate) fn unscoped_pending_op(state: &TuiState) -> Option<&PendingOp> {
    state
        .notifications
        .pending_op
        .as_ref()
        .filter(|op| !op.kind.uses_scoped_indicator())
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
    if let Some(op) = unscoped_pending_op(state) {
        return StatusMessage::new(pending_op_status(state, op), accent_color()).passing();
    }
    if let Some(toast) = &state.notifications.toast {
        return StatusMessage::new(toast.message.clone(), toast_color(toast.kind)).passing();
    }
    if let Some(form) = state.overlay.pending_forms.first() {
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
    let text = match count {
        0 => return None,
        _ if shown_as_message => return None,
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

pub(crate) fn bridge_status_color(status: &BridgeStatus) -> Color {
    match status {
        BridgeStatus::Connected => ok_color(),
        BridgeStatus::Connecting | BridgeStatus::Reconnecting | BridgeStatus::Closed => {
            warn_color()
        }
        BridgeStatus::CannotConnect(_) | BridgeStatus::AuthFailed => err_color(),
    }
}

fn needed_badges(state: &TuiState) -> Vec<StatusBadge> {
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
    std::iter::once(mode_badge(state))
        .chain(pending_form_badge(state))
        .chain(queued)
        .chain(workers)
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

    fn push(&mut self, text: String, style: Style, target: Option<HitTarget>) {
        let gap = if self.used == 0 {
            1
        } else {
            BETWEEN_BADGES.width()
        };
        let text = truncate_width(&text, self.room().saturating_sub(gap));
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
    let needed = needed_badges(state);
    let needed_width = badges_width(&needed);
    let message = status_message(state);
    let message_room = usize::from(area.width).saturating_sub(needed_width + 1);
    let above = message.passing && message.text.width() > message_room;
    if above {
        render_message_above_the_input(frame, body_area, &message, hit_map);
    }
    let mut row = StatusRow::new(area, hit_map);
    if !above && !message.text.is_empty() {
        row.push(
            truncate_width(&message.text, message_room),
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
        row.push(badge.text, style, badge.target);
    }
    let help_width = BETWEEN_BADGES.width() + HELP_COMMAND.width() + 1;
    for badge in bridge_badge(state).into_iter().chain(usage_badges(state)) {
        if row.room() >= BETWEEN_BADGES.width() + badge.text.width() + help_width {
            row.push(badge.text, Style::default().fg(badge.color), badge.target);
        }
    }
    if row.room() >= help_width {
        row.push_right(HELP_COMMAND, HitTarget::StatusHelp);
    }
    frame.render_widget(Paragraph::new(Line::from(row.spans)), area);
}

fn render_message_above_the_input(
    frame: &mut Frame<'_>,
    body_area: Rect,
    message: &StatusMessage,
    hit_map: &mut HitMap,
) {
    let rows = wrap_words(
        &message.text,
        usize::from(body_area.width).saturating_sub(2),
    );
    let height = u16::try_from(rows.len())
        .unwrap_or(u16::MAX)
        .min(body_area.height);
    let area = Rect::new(
        body_area.x,
        body_area.bottom() - height,
        body_area.width,
        height,
    );
    let style = Style::default().fg(message.color).bg(surface_bg());
    let lines = rows
        .into_iter()
        .map(|row| Line::raw(format!(" {}", row.text)))
        .collect::<Vec<_>>();
    hit_map.mask_rect(area);
    hit_map.push_target(area, HitTarget::ToastDismiss);
    frame.render_widget(Clear, area);
    frame.render_widget(Paragraph::new(lines).style(style), area);
}
