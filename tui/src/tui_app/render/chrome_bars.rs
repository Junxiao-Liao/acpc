use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use rust_i18n::t;
use unicode_width::UnicodeWidthStr;

use super::core::{
    compact_endpoint, configured_tier_effort, configured_tier_model, harness_default_model,
    truncate_width,
};
use crate::strings::{app, bridge};
use crate::tui_app::state::{ToastKind, TuiState, WorkersFocus};
use crate::tui_app::theme::{
    SPINNER, accent_color, accent_style, err_color, ok_color, text_faint_color, text_muted_color,
    text_muted_style, text_strong_style, tool_color, warn_color,
};
use crate::tui_app::ui_chrome::{HitMap, HitTarget};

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
    Some(parts.join("->"))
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
    let (message, message_color, dismissible) = if let Some(op) = state
        .notifications
        .pending_op
        .as_ref()
        .filter(|op| !op.kind.uses_scoped_indicator())
    {
        let spin = SPINNER[(state.viewport.tick as usize) % SPINNER.len()];
        let secs = op.started_at.elapsed().as_secs();
        (
            t!(app::OP_STATUS, spin = spin, label = op.label, secs = secs).into_owned(),
            accent_color(),
            false,
        )
    } else if let Some(toast) = &state.notifications.toast {
        let color = match toast.kind {
            ToastKind::Info => tool_color(),
            ToastKind::Success => ok_color(),
            ToastKind::Error => err_color(),
        };
        (toast.message.clone(), color, true)
    } else if let Some(form) = state.overlay.pending_forms.first() {
        (
            t!(app::FORM_OPEN_HINT, message = form.message).into_owned(),
            warn_color(),
            false,
        )
    } else if !state.notifications.notice.is_empty() {
        (
            state.notifications.notice.clone(),
            text_muted_color(),
            false,
        )
    } else if state.session.active_turn.is_some() {
        let spin = SPINNER[(state.viewport.tick as usize) % SPINNER.len()];
        let elapsed = state
            .session
            .turn_started_at
            .map_or_default(|start| format!("{}s", start.elapsed().as_secs()));
        (
            t!(app::WORKING, spin = spin, elapsed = elapsed).into_owned(),
            accent_color(),
            false,
        )
    } else {
        (String::new(), text_faint_color(), false)
    };

    let help_text = " /help ";
    let help_w = help_text.width();
    let content_width = width.saturating_sub(help_w + 1);
    let mut spans = Vec::new();
    let mut x = area.x + 1;
    let mut used = 1usize;
    spans.push(Span::raw(" "));

    let message_budget = content_width.saturating_sub(1);
    let message = truncate_width(&message, message_budget);
    let message_w = message.width();
    let mut has_content = !message.is_empty();
    if has_content {
        spans.push(Span::styled(message, Style::default().fg(message_color)));
        if dismissible {
            hit_map.push_target(
                Rect::new(x, area.y, message_w as u16, 1),
                HitTarget::ToastDismiss,
            );
        }
        x = x.saturating_add(message_w as u16);
        used += message_w;
    }

    let scoped_op_shown = state
        .notifications
        .pending_op
        .as_ref()
        .is_some_and(|op| !op.kind.uses_scoped_indicator());
    let form_message_shown = !scoped_op_shown
        && state.notifications.toast.is_none()
        && !state.overlay.pending_forms.is_empty();
    let mut items: Vec<(String, Color, Option<HitTarget>)> = Vec::new();
    let (mode_label, mode_policy) = crate::tui_app::preference_actions::effective_mode_badge(state);
    let mode_color = match mode_policy {
        acpc_protocol::approval_mode::ApprovalPolicy::Bypass => err_color(),
        acpc_protocol::approval_mode::ApprovalPolicy::Auto => tool_color(),
        acpc_protocol::approval_mode::ApprovalPolicy::AllowEdits => warn_color(),
        acpc_protocol::approval_mode::ApprovalPolicy::Manual => text_faint_color(),
    };
    items.push((
        t!(app::MODE_BADGE, label = mode_label).into_owned(),
        mode_color,
        Some(HitTarget::StatusMode),
    ));
    if let Some(topology) = compact_topology_label(state) {
        items.push((topology, accent_color(), Some(HitTarget::StatusFusion)));
    }
    if !state.overlay.pending_forms.is_empty() && !form_message_shown {
        items.push((
            t!(app::FORM_BADGE, count = state.overlay.pending_forms.len()).into_owned(),
            warn_color(),
            Some(HitTarget::StatusForm),
        ));
    }
    if state.session.queued_count > 0 {
        items.push((
            t!(app::QUEUED_BADGE, count = state.session.queued_count).into_owned(),
            warn_color(),
            None,
        ));
    }
    if state.workers_pane_visible() {
        items.push((
            t!(app::WORKERS_BADGE, count = state.streaming.workers.len()).into_owned(),
            tool_color(),
            Some(HitTarget::StatusWorkers),
        ));
    }
    if state.notifications.bridge_active {
        items.push((t!(bridge::BADGE).into_owned(), ok_color(), None));
    } else if state.notifications.bridge_reconnecting {
        items.push((
            t!(bridge::BADGE_RECONNECTING).into_owned(),
            warn_color(),
            None,
        ));
    } else if state.notifications.bridge_auth_failed {
        items.push((
            t!(bridge::BADGE_AUTH_FAILED).into_owned(),
            err_color(),
            None,
        ));
    }
    if !state.notifications.usage_summary.is_empty() {
        items.push((
            state.notifications.usage_summary.clone(),
            text_muted_color(),
            None,
        ));
    }

    for (text, color, target) in items {
        let item_w = text.width();
        let gap = if has_content { 2usize } else { 0 };
        let needed = item_w + gap;
        if used + needed > content_width {
            continue;
        }
        if gap > 0 {
            spans.push(Span::raw("  "));
            x = x.saturating_add(2);
        }
        let item_x = x;
        let workers_badge_focused = matches!(&target, Some(HitTarget::StatusWorkers))
            && state.streaming.workers_focus == WorkersFocus::Badge;
        let item_style = if workers_badge_focused {
            accent_style().add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(color)
        };
        spans.push(Span::styled(text, item_style));
        if let Some(target) = target {
            hit_map.push_target(Rect::new(item_x, area.y, item_w as u16, 1), target);
        }
        x = x.saturating_add(item_w as u16);
        used += needed;
        has_content = true;
    }

    let help_x = area.x + area.width.saturating_sub(help_w as u16);
    let current_end = x.saturating_sub(area.x) as usize;
    if current_end < width.saturating_sub(help_w) {
        spans.push(Span::raw(
            " ".repeat(width.saturating_sub(help_w) - current_end),
        ));
    }
    hit_map.push_target(
        Rect::new(help_x, area.y, help_w as u16, 1),
        HitTarget::StatusHelp,
    );
    spans.push(Span::styled(
        help_text,
        Style::default().fg(text_faint_color()),
    ));
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}
