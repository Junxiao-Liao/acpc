use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Paragraph};
use unicode_width::UnicodeWidthStr;

use rust_i18n::t;

use crate::strings::{app, bridge};
use crate::tui_app::commands::match_slash_commands;
use crate::tui_app::overlay_state::Overlay;
use crate::tui_app::render_approval::{approval_height_for, render_approval_card};
use crate::tui_app::render_overlays::render_overlay;
use crate::tui_app::render_popups::{render_file_popup, render_slash_popup};
use crate::tui_app::render_transcript::render_body;
use crate::tui_app::screen_selection::apply_screen_highlight;
use crate::tui_app::state::{RenderMetrics, ToastKind, TuiState, WorkersFocus};
use crate::tui_app::theme::{
    SPINNER, accent_color, accent_style, border_color, border_focus_color, err_color, ok_color,
    text_faint_color, text_muted_color, text_muted_style, text_strong_style, tool_color,
    warn_color,
};
use crate::tui_app::ui_chrome::{HitMap, HitTarget};
use crate::tui_app::ui_hover::apply_hover_highlight;

pub fn draw(frame: &mut Frame<'_>, state: &TuiState, metrics: &mut RenderMetrics) {
    metrics.hit_map = HitMap::default();
    let area = frame.area();
    metrics.screen_area = area;
    if area.width < 12 || area.height < 6 {
        return;
    }
    frame.render_widget(
        Block::default().style(Style::default().bg(crate::tui_app::theme::canvas_bg())),
        area,
    );

    let picker_over_fullscreen = matches!(&state.overlay, Some(Overlay::ModelPicker(picker))
    if matches!(
        picker.return_overlay.as_deref(),
        Some(
            Overlay::Tiers(_)
                | Overlay::Connect(_)
                | Overlay::Help { .. }
                | Overlay::WorkerInspector { .. },
        )
    ));
    let fullscreen_overlay = picker_over_fullscreen
        || matches!(
            state.overlay,
            Some(
                Overlay::Tiers(_)
                    | Overlay::Connect(_)
                    | Overlay::Help { .. }
                    | Overlay::WorkerInspector { .. },
            )
        );
    if !fullscreen_overlay {
        let approval_height = state
            .pending_permissions
            .first()
            .map(|card| approval_height_for(area.width, card))
            .unwrap_or(0);
        let composer_max = (area.height / 3).clamp(1, 6) as usize;
        let composer_rows = state
            .editor
            .visual_height(area.width as usize, composer_max);

        let vertical = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(1),
                Constraint::Length(1),
                Constraint::Min(4),
                Constraint::Length(approval_height),
                Constraint::Length(1),
                Constraint::Length(composer_rows),
                Constraint::Length(1),
            ])
            .split(area);

        let header_area = vertical[0];
        let header_rule_area = vertical[1];
        let body_area = vertical[2];
        let approval_area = vertical[3];
        let composer_rule_area = vertical[4];
        let composer_area = vertical[5];
        let footer_area = vertical[6];

        metrics.composer_area = composer_area;
        render_header(frame, header_area, state, &mut metrics.hit_map);
        render_hairline(frame, header_rule_area, border_color());
        render_body(frame, body_area, state, metrics);

        if approval_height > 0
            && let Some(card) = state.pending_permissions.first()
        {
            let approval_actor = card
                .origin
                .as_deref()
                .and_then(|origin| {
                    state
                        .workers
                        .values()
                        .find(|w| {
                            origin == w.name
                                || origin == w.session_id
                                || origin.ends_with(&format!(" · {}", w.name))
                        })
                        .or_else(|| {
                            state
                                .workers
                                .values()
                                .find(|w| origin.contains(&w.session_id))
                        })
                })
                .map(|w| crate::tui_app::worker_display::worker_actor_label(w, state))
                .filter(|label| !label.is_empty())
                .or_else(|| crate::tui_app::worker_display::active_actor_label(state));
            render_approval_card(
                frame,
                approval_area,
                card,
                approval_actor.as_deref(),
                state.approval_selected,
                state.approval_in_grace(),
                &mut metrics.hit_map,
            );
        }

        let rule_color = if state.active_turn.is_some() || state.pending_op.is_some() {
            accent_color()
        } else if state.overlay.is_none() {
            border_focus_color()
        } else {
            border_color()
        };
        render_hairline(frame, composer_rule_area, rule_color);
        let max_scroll = metrics
            .total_lines
            .saturating_sub(metrics.transcript_area.height as usize);
        let visible_scroll = state.transcript_unread_lines(metrics).min(max_scroll);
        if visible_scroll > 0 {
            let jump = t!(app::SCROLL_NEW, count = visible_scroll).into_owned();
            let jump_w = jump.width() as u16;
            if composer_rule_area.width > jump_w + 2 {
                let x = composer_rule_area.x + composer_rule_area.width - jump_w - 1;
                metrics.hit_map.push_target(
                    Rect::new(x, composer_rule_area.y, jump_w, 1),
                    HitTarget::StatusScrollBottom,
                );
                frame.render_widget(
                    Paragraph::new(Span::styled(
                        jump,
                        accent_style().add_modifier(Modifier::BOLD),
                    )),
                    Rect::new(x, composer_rule_area.y, jump_w, 1),
                );
            }
        }

        let placeholder = if state.harness.is_empty() {
            t!(app::PLACEHOLDER_CONNECT)
        } else if !state.session_connected {
            t!(app::PLACEHOLDER_START)
        } else if state.active_turn.is_some() {
            t!(app::PLACEHOLDER_QUEUE)
        } else {
            t!(app::PLACEHOLDER_DEFAULT)
        };
        let composer_focused = state.overlay.is_none();
        let rendered = if composer_area.height > 0 && composer_area.width > 0 {
            let rendered = state.editor.render(
                composer_area.width as usize,
                composer_area.height as usize,
                composer_focused,
                placeholder.as_ref(),
            );
            frame.render_widget(Paragraph::new(rendered.lines.clone()), composer_area);
            if composer_focused {
                metrics
                    .hit_map
                    .push_target(composer_area, HitTarget::Composer);
            }
            Some(rendered)
        } else {
            None
        };
        render_status_bar(frame, footer_area, state, &mut metrics.hit_map);

        if state.overlay.is_none() {
            let matches = match_slash_commands(state.editor.text());
            if !matches.is_empty() {
                render_slash_popup(
                    frame,
                    composer_rule_area,
                    &matches,
                    state.slash_selected,
                    &mut metrics.hit_map,
                );
            } else {
                render_file_popup(frame, composer_rule_area, state, &mut metrics.hit_map);
            }
            if let Some(rendered) = rendered
                && (state.pending_permissions.is_empty() || !state.editor.is_empty())
            {
                let cx = composer_area
                    .x
                    .saturating_add(rendered.cursor_col)
                    .min(composer_area.right().saturating_sub(1));
                let cy = composer_area
                    .y
                    .saturating_add(rendered.cursor_row)
                    .min(composer_area.bottom().saturating_sub(1));
                frame.set_cursor_position((cx, cy));
            }
        }
    }

    if let Some(overlay) = &state.overlay {
        render_overlay(frame, area, state, overlay, &mut metrics.hit_map);
    }

    metrics.frame_buffer = Some(frame.buffer_mut().clone());
    if state.screen_selection.is_some() {
        apply_screen_highlight(frame.buffer_mut(), state.screen_selection.as_ref());
    }
    apply_hover_highlight(
        frame.buffer_mut(),
        &metrics.hit_map,
        state.hover_target.as_ref(),
    );
}

pub(crate) fn render_hairline(frame: &mut Frame<'_>, area: Rect, color: Color) {
    if area.height == 0 {
        return;
    }
    frame.render_widget(
        Paragraph::new(Span::styled(
            "─".repeat(area.width as usize),
            Style::default().fg(color),
        )),
        area,
    );
}

pub(crate) fn truncate_width(text: &str, width: usize) -> String {
    if width == 0 {
        return String::new();
    }
    if text.width() <= width {
        return text.to_owned();
    }
    if width == 1 {
        return "…".to_owned();
    }
    let mut out = String::new();
    let mut used = 0usize;
    for ch in text.chars() {
        let ch_w = unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0);
        if used + ch_w + 1 > width {
            break;
        }
        out.push(ch);
        used += ch_w;
    }
    out.push('…');
    out
}

fn render_header(frame: &mut Frame<'_>, area: Rect, state: &TuiState, hit_map: &mut HitMap) {
    let model = state.controls.current_model.as_deref().unwrap_or("default");
    let harness = if state.harness.is_empty() {
        t!(app::NO_HARNESS).into_owned()
    } else {
        state.harness.clone()
    };
    let mut right = format!("{harness}/{model}");
    let harness_w = harness.width() as u16;
    let model_w = model.width() as u16;
    let effort = state
        .controls
        .thought_level_option()
        .and_then(|option| option.current_value_str().map(str::to_owned))
        .filter(|level| !level.is_empty())
        .map(|level| format!(" · {level}"));
    let tier = state.orchestration.as_ref().map(|active| {
        if active.middle.is_some() {
            t!(app::TIER_BADGE_THREE).into_owned()
        } else {
            t!(app::TIER_BADGE_TWO).into_owned()
        }
    });
    if let Some(text) = &effort {
        right.push_str(text);
    }
    if let Some(text) = &tier {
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
    if right_w > max_right
        && let Some(text) = &tier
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
        &state.local_cwd.display().to_string(),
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
        if let Some(text) = &tier
            && right.ends_with(text)
        {
            let badge = text.trim_start();
            let badge_w = badge.width() as u16;
            hit_map.push_target(
                Rect::new(
                    area.x + area.width.saturating_sub(badge_w),
                    area.y,
                    badge_w,
                    1,
                ),
                HitTarget::StatusFusion,
            );
        }
    }
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}

fn render_status_bar(frame: &mut Frame<'_>, area: Rect, state: &TuiState, hit_map: &mut HitMap) {
    if area.width == 0 {
        return;
    }
    let width = area.width as usize;
    let (message, message_color, dismissible) = if let Some(op) = state
        .pending_op
        .as_ref()
        .filter(|op| !op.kind.uses_scoped_indicator())
    {
        let spin = SPINNER[(state.tick as usize) % SPINNER.len()];
        let secs = op.started_at.elapsed().as_secs();
        (
            t!(app::OP_STATUS, spin = spin, label = op.label, secs = secs).into_owned(),
            accent_color(),
            false,
        )
    } else if let Some(toast) = &state.toast {
        let color = match toast.kind {
            ToastKind::Info => tool_color(),
            ToastKind::Success => ok_color(),
            ToastKind::Error => err_color(),
        };
        (toast.message.clone(), color, true)
    } else if let Some(form) = state.pending_forms.first() {
        (
            t!(app::FORM_OPEN_HINT, message = form.message).into_owned(),
            warn_color(),
            false,
        )
    } else if !state.notice.is_empty() {
        (state.notice.clone(), text_muted_color(), false)
    } else if state.active_turn.is_some() {
        let spin = SPINNER[(state.tick as usize) % SPINNER.len()];
        let elapsed = state
            .turn_started_at
            .map(|start| format!("{}s", start.elapsed().as_secs()))
            .unwrap_or_default();
        (
            t!(app::WORKING, spin = spin, elapsed = elapsed).into_owned(),
            accent_color(),
            false,
        )
    } else if !state.session_connected {
        (t!(app::OFFLINE).into_owned(), warn_color(), false)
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

    let offline_message = message == t!(app::OFFLINE);
    let message_budget = content_width.saturating_sub(1);
    let message = truncate_width(&message, message_budget);
    let message_w = message.width();
    if !message.is_empty() {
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
        .pending_op
        .as_ref()
        .is_some_and(|op| !op.kind.uses_scoped_indicator());
    let form_message_shown =
        !scoped_op_shown && state.toast.is_none() && !state.pending_forms.is_empty();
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
    if !state.pending_forms.is_empty() && !form_message_shown {
        items.push((
            t!(app::FORM_BADGE, count = state.pending_forms.len()).into_owned(),
            warn_color(),
            Some(HitTarget::StatusForm),
        ));
    }
    if state.queued_count > 0 {
        items.push((
            t!(app::QUEUED_BADGE, count = state.queued_count).into_owned(),
            warn_color(),
            None,
        ));
    }
    if !state.session_connected && !offline_message {
        items.push((t!(app::OFFLINE).into_owned(), warn_color(), None));
    }
    if state.workers_pane_visible() {
        items.push((
            t!(app::WORKERS_BADGE, count = state.workers.len()).into_owned(),
            tool_color(),
            Some(HitTarget::StatusWorkers),
        ));
    }
    if state.bridge_active {
        items.push((t!(bridge::BADGE).into_owned(), ok_color(), None));
    } else if state.bridge_reconnecting {
        items.push((
            t!(bridge::BADGE_RECONNECTING).into_owned(),
            warn_color(),
            None,
        ));
    } else if state.bridge_auth_failed {
        items.push((
            t!(bridge::BADGE_AUTH_FAILED).into_owned(),
            err_color(),
            None,
        ));
    }
    if !state.usage_summary.is_empty() {
        items.push((state.usage_summary.clone(), text_muted_color(), None));
    }

    for (text, color, target) in items {
        let item_w = text.width();
        let needed = item_w + 3;
        if used + needed > content_width {
            continue;
        }
        spans.push(Span::styled(" · ", Style::default().fg(text_faint_color())));
        x = x.saturating_add(3);
        let item_x = x;
        let workers_badge_focused = matches!(&target, Some(HitTarget::StatusWorkers))
            && state.workers_focus == WorkersFocus::Badge;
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
