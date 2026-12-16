use acpc_protocol::approvals::PermissionCard;
use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Clear, Paragraph};
use unicode_width::UnicodeWidthStr;

use crate::tui_app::commands::{SlashCommand, match_slash_commands};
use crate::tui_app::overlay_state::Overlay;
use crate::tui_app::render_overlays::render_overlay;
use crate::tui_app::render_transcript::render_body;
use crate::tui_app::selection::apply_screen_highlight;
use crate::tui_app::state::{RenderMetrics, ToastKind, TuiState};
use crate::tui_app::theme::{
    ACCENT, BORDER, BORDER_FOCUS, ERR_COLOR, OK_COLOR, ROW_FOCUS_BG, SPINNER, TEXT_FAINT,
    TEXT_MUTED, TEXT_STRONG, TOOL_COLOR, WARN_COLOR,
};
use crate::tui_app::ui_chrome::{HitMap, HitTarget, apply_hover_highlight};

pub fn draw(frame: &mut Frame<'_>, state: &TuiState, metrics: &mut RenderMetrics) {
    metrics.hit_map = HitMap::default();
    let area = frame.area();
    if area.width < 12 || area.height < 6 {
        return;
    }

    let fullscreen_overlay = matches!(
        state.overlay,
        Some(Overlay::Setup(_) | Overlay::Help { .. })
    );
    if !fullscreen_overlay {
        let approval_height = if state.pending_permissions.is_empty() {
            0
        } else {
            4
        };
        let has_banner = approval_height == 0
            && (state.toast.is_some()
                || state
                    .pending_op
                    .as_ref()
                    .is_some_and(|op| !op.kind.uses_scoped_indicator())
                || !state.pending_forms.is_empty()
                || !state.notice.is_empty());
        let notice_height = u16::from(has_banner);
        let composer_max = (area.height / 3).clamp(1, 6) as usize;
        let composer_rows = state
            .editor
            .visual_height(area.width as usize, composer_max);

        let vertical = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Min(4),
                Constraint::Length(approval_height),
                Constraint::Length(notice_height),
                Constraint::Length(1),
                Constraint::Length(composer_rows),
                Constraint::Length(1),
                Constraint::Length(1),
            ])
            .split(area);

        let body_area = vertical[0];
        let approval_area = vertical[1];
        let notice_area = vertical[2];
        let top_rule_area = vertical[3];
        let composer_area = vertical[4];
        let bottom_rule_area = vertical[5];
        let status_area = vertical[6];

        metrics.composer_area = composer_area;
        render_body(frame, body_area, state, metrics);

        if approval_height > 0
            && let Some(card) = state.pending_permissions.first()
        {
            render_approval_card(
                frame,
                approval_area,
                card,
                state.approval_selected,
                state.approval_in_grace(),
                &mut metrics.hit_map,
            );
        } else if notice_height > 0 {
            render_notice_line(frame, notice_area, state, &mut metrics.hit_map);
        }

        let rule = "─".repeat(area.width as usize);
        let rule_color = if state.active_turn.is_some() || state.pending_op.is_some() {
            ACCENT
        } else if state.overlay.is_none() {
            BORDER_FOCUS
        } else {
            BORDER
        };
        frame.render_widget(
            Paragraph::new(Span::styled(rule.clone(), Style::default().fg(rule_color))),
            top_rule_area,
        );
        frame.render_widget(
            Paragraph::new(Span::styled(rule, Style::default().fg(BORDER))),
            bottom_rule_area,
        );

        let placeholder = if state.harness.is_empty() {
            "Run /setup to configure a harness"
        } else if !state.session_connected {
            "Type a message to connect, or /connect"
        } else if state.active_turn.is_some() {
            "Type to queue a follow-up (Esc cancels)"
        } else {
            "Type a message or /help"
        };
        let composer_focused = state.overlay.is_none();
        let rendered = state.editor.render(
            composer_area.width as usize,
            composer_area.height as usize,
            composer_focused,
            placeholder,
        );
        frame.render_widget(Paragraph::new(rendered.lines), composer_area);
        if composer_focused {
            metrics
                .hit_map
                .push_target(composer_area, HitTarget::Composer);
        }
        render_status_bar(frame, status_area, state, &mut metrics.hit_map);

        if state.overlay.is_none() {
            let matches = match_slash_commands(state.editor.text());
            if !matches.is_empty() {
                render_slash_popup(
                    frame,
                    top_rule_area,
                    &matches,
                    state.slash_selected,
                    &mut metrics.hit_map,
                );
            }
            if state.pending_permissions.is_empty() || !state.editor.is_empty() {
                frame.set_cursor_position((
                    composer_area.x.saturating_add(rendered.cursor_col),
                    composer_area.y.saturating_add(rendered.cursor_row),
                ));
            }
        }
    }

    if let Some(overlay) = &state.overlay {
        render_overlay(frame, area, state, overlay, &mut metrics.hit_map);
    }

    if state.screen_selection.is_some() {
        metrics.frame_buffer = Some(frame.buffer_mut().clone());
        apply_screen_highlight(frame.buffer_mut(), state.screen_selection.as_ref());
    } else {
        metrics.frame_buffer = None;
    }
    apply_hover_highlight(
        frame.buffer_mut(),
        &metrics.hit_map,
        state.hover_target.as_ref(),
    );
}

fn render_approval_card(
    frame: &mut Frame<'_>,
    area: Rect,
    card: &PermissionCard,
    selected: usize,
    in_grace: bool,
    hit_map: &mut HitMap,
) {
    let choices = approval_choices(card);
    let mut button_spans = vec![Span::raw("  ")];
    let mut col = area.x + 3;
    let btn_y = area.y + 2;
    for (idx, (key, label)) in choices.iter().enumerate() {
        let style = if idx == selected.min(choices.len().saturating_sub(1)) {
            Style::default()
                .fg(Color::Black)
                .bg(ACCENT)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(TEXT_MUTED)
        };
        let text = format!(" [{key}] {label} ");
        let w = text.width() as u16;
        hit_map.push_target(Rect::new(col, btn_y, w, 1), HitTarget::ApprovalChoice(idx));
        button_spans.push(Span::styled(text, style));
        button_spans.push(Span::raw(" "));
        col = col.saturating_add(w + 1);
    }
    let title = if in_grace {
        " Approval… "
    } else {
        " Approval "
    };
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Thick)
        .border_style(Style::default().fg(WARN_COLOR))
        .title(Span::styled(
            title,
            Style::default().fg(WARN_COLOR).add_modifier(Modifier::BOLD),
        ));
    let lines = vec![
        Line::from(Span::styled(
            format!("  {}", card.title),
            Style::default()
                .fg(TEXT_STRONG)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from(button_spans),
    ];
    frame.render_widget(Paragraph::new(lines).block(block), area);
}

pub fn approval_choices(card: &PermissionCard) -> Vec<(&'static str, &'static str)> {
    let mut list = Vec::new();
    if card.can_approve {
        list.push(("y", "Approve"));
    }
    if card.can_always_this_session {
        list.push(("a", "Always"));
    }
    list.push(("n", "Deny"));
    list.push(("Esc", "Cancel"));
    list
}

fn render_notice_line(frame: &mut Frame<'_>, area: Rect, state: &TuiState, hit_map: &mut HitMap) {
    let (text, color, dismissible) = if let Some(op) = state
        .pending_op
        .as_ref()
        .filter(|op| !op.kind.uses_scoped_indicator())
    {
        let spin = SPINNER[(state.tick as usize) % SPINNER.len()];
        let secs = op.started_at.elapsed().as_secs();
        (
            format!("  {spin} {} ({secs}s · Esc to cancel)", op.label),
            ACCENT,
            false,
        )
    } else if let Some(toast) = &state.toast {
        let color = match toast.kind {
            ToastKind::Info => TOOL_COLOR,
            ToastKind::Success => OK_COLOR,
            ToastKind::Error => ERR_COLOR,
        };
        (format!("  {}", toast.message), color, true)
    } else if let Some(form) = state.pending_forms.first() {
        (
            format!("  Form requested: {}  [Ctrl+F open form]", form.message),
            WARN_COLOR,
            false,
        )
    } else {
        (format!("  {}", state.notice), TEXT_MUTED, false)
    };
    if dismissible {
        hit_map.push_target(area, HitTarget::ToastDismiss);
    }
    frame.render_widget(
        Paragraph::new(Span::styled(text, Style::default().fg(color))),
        area,
    );
}

fn render_status_bar(frame: &mut Frame<'_>, area: Rect, state: &TuiState, hit_map: &mut HitMap) {
    let model = state.controls.current_model.as_deref().unwrap_or("default");
    let harness_text = if state.harness.is_empty() {
        "no-harness".to_owned()
    } else {
        state.harness.clone()
    };
    let model_text = format!("({model})");
    let tier_text = state.tier_summary();

    let mut left_parts = vec![
        Span::styled(
            " acpc",
            Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
        ),
        Span::styled(" · ", Style::default().fg(TEXT_FAINT)),
    ];
    let mut col = area.x + 8;

    let hw = harness_text.width() as u16;
    hit_map.push_target(Rect::new(col, area.y, hw, 1), HitTarget::StatusHarnesses);
    left_parts.push(Span::styled(harness_text, Style::default().fg(TEXT_STRONG)));
    col += hw;

    left_parts.push(Span::raw(" "));
    col += 1;
    let mw = model_text.width() as u16;
    hit_map.push_target(Rect::new(col, area.y, mw, 1), HitTarget::StatusModel);
    left_parts.push(Span::styled(model_text, Style::default().fg(TEXT_MUTED)));
    col += mw;

    left_parts.push(Span::styled(" · ", Style::default().fg(TEXT_FAINT)));
    col += 3;
    let tw = tier_text.width() as u16;
    hit_map.push_target(Rect::new(col, area.y, tw, 1), HitTarget::StatusFusion);
    left_parts.push(Span::styled(tier_text, Style::default().fg(TOOL_COLOR)));
    col += tw;

    if state.active_turn.is_some() {
        let spinner = SPINNER[(state.tick as usize) % SPINNER.len()];
        let elapsed = state
            .turn_started_at
            .map(|start| format!("{}s", start.elapsed().as_secs()))
            .unwrap_or_default();
        let seg = format!(" · {spinner} {elapsed}");
        col += seg.width() as u16;
        left_parts.push(Span::styled(seg, Style::default().fg(ACCENT)));
    }
    if state.queued_count > 0 {
        let seg = format!(" · {} queued", state.queued_count);
        col += seg.width() as u16;
        left_parts.push(Span::styled(seg, Style::default().fg(WARN_COLOR)));
    }
    if state.bridge_active {
        let seg = " · bridge";
        col += seg.width() as u16;
        left_parts.push(Span::styled(seg, Style::default().fg(OK_COLOR)));
    }
    if !state.usage_summary.is_empty() {
        let seg = format!(" · {}", state.usage_summary);
        col += seg.width() as u16;
        left_parts.push(Span::styled(seg, Style::default().fg(TEXT_MUTED)));
    }

    let mut right_items: Vec<(String, Color, HitTarget)> = Vec::new();
    if state.scroll_from_bottom > 0 {
        right_items.push((
            format!("↓ {} lines", state.scroll_from_bottom),
            ACCENT,
            HitTarget::StatusScrollBottom,
        ));
    }
    if !state.session_connected {
        right_items.push(("[offline]".to_owned(), WARN_COLOR, HitTarget::StatusHelp));
    }
    right_items.push((
        if state.copy_mode {
            "[Copy Mode ON]".to_owned()
        } else {
            "[Copy]".to_owned()
        },
        if state.copy_mode {
            WARN_COLOR
        } else {
            TEXT_FAINT
        },
        HitTarget::StatusCopyMode,
    ));
    right_items.push((
        "[Workers]".to_owned(),
        if state.show_workers_pane {
            TOOL_COLOR
        } else {
            TEXT_FAINT
        },
        HitTarget::StatusWorkers,
    ));
    right_items.push(("/help ".to_owned(), TEXT_FAINT, HitTarget::StatusHelp));

    let right_w: usize = right_items.iter().map(|(t, _, _)| t.width() + 1).sum();
    let width = area.width as usize;
    let left_w = (col - area.x) as usize;
    if left_w + right_w + 1 < width {
        let pad = width - left_w - right_w;
        left_parts.push(Span::raw(" ".repeat(pad)));
        let mut rx = area.x + (left_w + pad) as u16;
        for (text, color, target) in right_items {
            let w = text.width() as u16;
            hit_map.push_target(Rect::new(rx, area.y, w, 1), target);
            left_parts.push(Span::styled(text, Style::default().fg(color)));
            left_parts.push(Span::raw(" "));
            rx += w + 1;
        }
    }
    frame.render_widget(Paragraph::new(Line::from(left_parts)), area);
}

fn render_slash_popup(
    frame: &mut Frame<'_>,
    anchor: Rect,
    matches: &[&'static SlashCommand],
    selected: usize,
    hit_map: &mut HitMap,
) {
    let visible = matches.len().min(8);
    let height = visible as u16 + 2;
    if anchor.y < height {
        return;
    }
    let width = anchor.width.clamp(24, 72);
    let popup = Rect::new(anchor.x, anchor.y - height, width, height);
    frame.render_widget(Clear, popup);

    let focused = selected.min(matches.len().saturating_sub(1));
    let start = focused.saturating_sub(visible.saturating_sub(1));
    let mut lines = Vec::with_capacity(visible);
    for (offset, cmd) in matches[start..start + visible].iter().enumerate() {
        let abs = start + offset;
        let is_sel = abs == focused;
        let bg = if is_sel { ROW_FOCUS_BG } else { Color::Reset };
        let marker = if is_sel { "▶ " } else { "  " };
        let name_col = format!("{:<14}", cmd.name);
        lines.push(Line::from(vec![
            Span::styled(marker, Style::default().fg(ACCENT).bg(bg)),
            Span::styled(
                name_col,
                Style::default()
                    .fg(if is_sel { ACCENT } else { TEXT_STRONG })
                    .bg(bg)
                    .add_modifier(if is_sel {
                        Modifier::BOLD
                    } else {
                        Modifier::empty()
                    }),
            ),
            Span::styled(cmd.description, Style::default().fg(TEXT_MUTED).bg(bg)),
        ]));
        hit_map.push_target(
            Rect::new(
                popup.x + 1,
                popup.y + 1 + offset as u16,
                popup.width.saturating_sub(2),
                1,
            ),
            HitTarget::SlashItem(abs),
        );
    }
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(BORDER_FOCUS))
        .title(Span::styled(" Commands ", Style::default().fg(TEXT_MUTED)));
    frame.render_widget(Paragraph::new(lines).block(block), popup);
}
