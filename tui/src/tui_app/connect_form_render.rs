use acpc_protocol::capabilities::HarnessLoginStatus;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use unicode_width::UnicodeWidthStr;

use crate::tui_app::background::PendingOpKind;
use crate::tui_app::overlay_state::{HarnessForm, HarnessFormSlot, RunnerConsent, format_cmd_line};
use crate::tui_app::state::TuiState;
use crate::tui_app::theme::{
    SPINNER, accent_color, accent_style, err_color, err_style, ok_color, ok_style, row_focus_bg,
    surface_bg, text_faint_color, text_muted_color, text_muted_style, text_strong_style,
    tool_color, user_color, warn_color, warn_style,
};
use crate::tui_app::ui_chrome::{
    HitMap, HitTarget, button_span, full_row, panel_block, styled_field_row,
};

pub fn render_harness_form_view(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &TuiState,
    form: &HarnessForm,
    hit_map: &mut HitMap,
) {
    let title = match &form.original_id {
        Some(id) => format!("Edit Harness '{id}'"),
        None => "Add Harness".to_owned(),
    };
    let block = panel_block(&title, true);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.height < 4 || inner.width < 20 {
        return;
    }

    let w = inner.width as usize;
    let field_w = w.saturating_sub(24).max(12);
    let focused_slot = form.focused_slot();
    let mut lines: Vec<Line<'static>> = Vec::new();
    let action_row = if form.show_advanced { 11usize } else { 8usize };
    let focus_logical_row = match focused_slot {
        HarnessFormSlot::CommandLine => 2,
        HarnessFormSlot::DefaultModel => 3,
        HarnessFormSlot::Login => 4,
        HarnessFormSlot::ToggleAdvanced => 6,
        HarnessFormSlot::IdOverride => 7,
        HarnessFormSlot::Env => 8,
        HarnessFormSlot::ConsumerSub => 9,
        HarnessFormSlot::Probe | HarnessFormSlot::Save | HarnessFormSlot::Cancel => action_row,
    };
    let extra_rows =
        usize::from(form.probe_status.is_some()) * 2 + usize::from(!form.error.is_empty()) * 2;
    let total_rows = action_row + 1 + extra_rows;
    let viewport = inner.height as usize;
    let max_scroll = total_rows.saturating_sub(viewport);
    let scroll = focus_logical_row
        .saturating_sub(viewport.saturating_sub(1))
        .min(max_scroll);
    let mut row_y = 0usize;

    let intro = if form.hint.is_empty() {
        "Enter command (e.g. `lh` or `codex-acp`). Bare commands auto-probe `<cmd> acp` then `<cmd>`."
    } else {
        form.hint.trim_start()
    };
    lines.push(Line::from(Span::styled(
        format!("  {intro}"),
        text_muted_style(),
    )));
    lines.push(Line::raw(""));
    row_y += 2;

    let derived = form.derived_id();
    let cmd_focused = focused_slot == HarnessFormSlot::CommandLine;
    let cmd_bg = if cmd_focused {
        row_focus_bg()
    } else {
        surface_bg()
    };
    let mut cmd_spans =
        form.command_line
            .render_spans(cmd_focused, "e.g. lh or codex-acp", false, field_w, cmd_bg);
    if !derived.is_empty() {
        cmd_spans.push(Span::styled(
            format!("  → id: {derived}"),
            ok_style().bg(cmd_bg),
        ));
    }
    lines.push(styled_field_row(
        cmd_focused,
        w,
        "Command",
        18,
        cmd_spans,
        if derived.is_empty() { "required" } else { "" },
    ));
    push_form_row_target(hit_map, inner, row_y, scroll, HitTarget::FormField(0));
    row_y += 1;

    let model_focused = focused_slot == HarnessFormSlot::DefaultModel;
    let model_bg = if model_focused {
        row_focus_bg()
    } else {
        surface_bg()
    };
    let model_hint = if !form.probed_models.is_empty() {
        format!("Enter to pick ({} discovered)", form.probed_models.len())
    } else {
        "optional · Probe discovers models".to_owned()
    };
    let model_spans = form.default_model.render_spans(
        model_focused,
        "(harness default)",
        false,
        field_w,
        model_bg,
    );
    lines.push(styled_field_row(
        model_focused,
        w,
        "Default model",
        18,
        model_spans,
        &model_hint,
    ));
    push_form_row_target(hit_map, inner, row_y, scroll, HitTarget::FormField(1));
    row_y += 1;

    let login_focused = focused_slot == HarnessFormSlot::Login;
    let login_bg = if login_focused {
        row_focus_bg()
    } else {
        surface_bg()
    };
    lines.push(styled_field_row(
        login_focused,
        w,
        "Login command",
        18,
        form.login.render_spans(
            login_focused,
            "optional · run with l in /connect (e.g. claude login)",
            false,
            field_w,
            login_bg,
        ),
        "",
    ));
    push_form_row_target(hit_map, inner, row_y, scroll, HitTarget::FormField(4));
    row_y += 1;

    lines.push(Line::raw(""));
    row_y += 1;

    let adv_focused = focused_slot == HarnessFormSlot::ToggleAdvanced;
    let adv_arrow = if form.show_advanced { "▾" } else { "▸" };
    lines.push(full_row(
        adv_focused,
        w,
        &format!("{adv_arrow} Advanced options (ID override, env, consumer-sub)"),
        "Space/Enter toggle",
        tool_color(),
        text_faint_color(),
    ));
    push_form_row_target(hit_map, inner, row_y, scroll, HitTarget::FormToggleAdvanced);
    row_y += 1;

    if form.show_advanced {
        let id_focused = focused_slot == HarnessFormSlot::IdOverride;
        let id_bg = if id_focused {
            row_focus_bg()
        } else {
            surface_bg()
        };
        lines.push(styled_field_row(
            id_focused,
            w,
            "Harness ID",
            18,
            form.id_override.render_spans(
                id_focused,
                &format!("auto ({derived})"),
                false,
                field_w,
                id_bg,
            ),
            "optional alias",
        ));
        push_form_row_target(hit_map, inner, row_y, scroll, HitTarget::FormField(2));
        row_y += 1;

        let env_focused = focused_slot == HarnessFormSlot::Env;
        let env_bg = if env_focused {
            row_focus_bg()
        } else {
            surface_bg()
        };
        lines.push(styled_field_row(
            env_focused,
            w,
            "Environment",
            18,
            form.env.render_spans(
                env_focused,
                "KEY=VALUE, ... (child env is isolated by default)",
                false,
                field_w,
                env_bg,
            ),
            "",
        ));
        push_form_row_target(hit_map, inner, row_y, scroll, HitTarget::FormField(3));
        row_y += 1;

        let sub_focused = focused_slot == HarnessFormSlot::ConsumerSub;
        let sub_bg = if sub_focused {
            row_focus_bg()
        } else {
            surface_bg()
        };
        let sub_text = if form.consumer_subscription {
            "[x] Yes · shows ToS reminder when used as automated worker"
        } else {
            "[ ] No · API / local key"
        };
        lines.push(styled_field_row(
            sub_focused,
            w,
            "Consumer sub",
            18,
            vec![Span::styled(
                sub_text.to_owned(),
                Style::default()
                    .fg(if form.consumer_subscription {
                        warn_color()
                    } else {
                        text_muted_color()
                    })
                    .bg(sub_bg),
            )],
            "Space toggle",
        ));
        push_form_row_target(hit_map, inner, row_y, scroll, HitTarget::FormField(5));
        row_y += 1;
    }

    lines.push(Line::raw(""));
    row_y += 1;

    let probe_label = if matches!(
        state.pending_op_kind(),
        Some(PendingOpKind::ProbingHarness(_))
    ) {
        let spin = SPINNER[(state.tick as usize) % SPINNER.len()];
        format!("{spin} Probing...")
    } else {
        "Probe".to_owned()
    };
    let probe_span = button_span(
        &probe_label,
        focused_slot == HarnessFormSlot::Probe,
        tool_color(),
    );
    let save_label = if matches!(state.pending_op_kind(), Some(PendingOpKind::SavingHarness)) {
        let spin = SPINNER[(state.tick as usize) % SPINNER.len()];
        format!("{spin} Saving...")
    } else {
        "Save".to_owned()
    };
    let save_span = button_span(
        &save_label,
        focused_slot == HarnessFormSlot::Save,
        accent_color(),
    );
    let cancel_span = button_span(
        "Cancel",
        focused_slot == HarnessFormSlot::Cancel,
        text_muted_color(),
    );
    let probe_w = probe_span.content.as_ref().width() as u16;
    let save_w = save_span.content.as_ref().width() as u16;
    let cancel_w = cancel_span.content.as_ref().width() as u16;
    let x0 = inner.x + 2;
    if let Some(rect) = form_row_rect(inner, row_y, scroll) {
        hit_map.push_target(
            Rect::new(x0, rect.y, probe_w, 1),
            HitTarget::FormProbeButton,
        );
        hit_map.push_target(
            Rect::new(x0 + probe_w + 2, rect.y, save_w, 1),
            HitTarget::FormSaveButton,
        );
        hit_map.push_target(
            Rect::new(x0 + probe_w + save_w + 4, rect.y, cancel_w, 1),
            HitTarget::FormCancelButton,
        );
    }
    lines.push(Line::from(vec![
        Span::raw("  "),
        probe_span,
        Span::raw("  "),
        save_span,
        Span::raw("  "),
        cancel_span,
    ]));

    if let Some(probe) = &form.probe_status {
        lines.push(Line::raw(""));
        let (msg, color) = match probe {
            Ok(summary) => (format!("  ✓ {summary}"), ok_color()),
            Err(err) => (format!("  × {err}"), err_color()),
        };
        lines.push(Line::from(Span::styled(msg, Style::default().fg(color))));
    }
    if !form.error.is_empty() {
        lines.push(Line::raw(""));
        lines.push(Line::from(Span::styled(
            format!("  × {}", form.error),
            err_style(),
        )));
    }
    let visible_lines: Vec<Line<'static>> = lines
        .into_iter()
        .skip(scroll)
        .take(inner.height as usize)
        .collect();
    frame.render_widget(Paragraph::new(visible_lines), inner);
    let cursor_target = match focused_slot {
        HarnessFormSlot::CommandLine => Some((&form.command_line, 2)),
        HarnessFormSlot::DefaultModel => Some((&form.default_model, 3)),
        HarnessFormSlot::Login => Some((&form.login, 4)),
        HarnessFormSlot::IdOverride if form.show_advanced => Some((&form.id_override, 7)),
        HarnessFormSlot::Env if form.show_advanced => Some((&form.env, 8)),
        _ => None,
    };
    if let Some((input, logical_row)) = cursor_target
        && let Some(rect) = form_row_rect(inner, logical_row as usize, scroll)
    {
        let cursor_x = inner
            .x
            .saturating_add(20 + input.cursor_visual_col(field_w) as u16);
        if cursor_x < inner.x.saturating_add(inner.width) {
            frame.set_cursor_position((cursor_x, rect.y));
        }
    }
}

fn form_row_rect(inner: Rect, logical_row: usize, scroll: usize) -> Option<Rect> {
    if logical_row < scroll || logical_row >= scroll + inner.height as usize {
        return None;
    }
    Some(Rect::new(
        inner.x,
        inner.y + (logical_row - scroll) as u16,
        inner.width,
        1,
    ))
}

fn push_form_row_target(
    hit_map: &mut HitMap,
    inner: Rect,
    logical_row: usize,
    scroll: usize,
    target: HitTarget,
) {
    if let Some(rect) = form_row_rect(inner, logical_row, scroll) {
        hit_map.push_target(rect, target);
    }
}

pub fn render_consent_view(
    frame: &mut Frame<'_>,
    area: Rect,
    consent: &RunnerConsent,
    hit_map: &mut HitMap,
) {
    let block = panel_block(
        &format!("Confirm {} Package Runner Consent", consent.runner),
        true,
    );
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let cmd = format_cmd_line(&consent.command, &consent.args);
    let mut lines = vec![
        Line::raw(""),
        Line::from(Span::styled(
            format!(
                "  '{}' ({}) was not found as a local binary on PATH.",
                consent.id, consent.name
            ),
            text_strong_style().add_modifier(Modifier::BOLD),
        )),
        Line::raw(""),
        Line::from(Span::styled(
            format!(
                "  Adding it configures {} to download and execute package '{}':",
                consent.runner, consent.package
            ),
            warn_style(),
        )),
        Line::from(vec![
            Span::styled("  Command: ", text_muted_style()),
            Span::styled(cmd, Style::default().fg(user_color())),
        ]),
    ];
    if !consent.runner_available {
        lines.push(Line::raw(""));
        lines.push(Line::from(Span::styled(
            format!("  Warning: '{}' was not found on PATH.", consent.runner),
            err_style(),
        )));
    }
    lines.push(Line::raw(""));
    let btn_y = inner.y + lines.len() as u16;
    let confirm = button_span("Confirm & Add (y)", true, accent_color());
    let cancel = button_span("Cancel (n)", false, text_muted_color());
    let cw = confirm.content.as_ref().width() as u16;
    let nw = cancel.content.as_ref().width() as u16;
    hit_map.push_target(
        Rect::new(inner.x + 2, btn_y, cw, 1),
        HitTarget::ConnectConsentConfirm,
    );
    hit_map.push_target(
        Rect::new(inner.x + 4 + cw, btn_y, nw, 1),
        HitTarget::ConnectConsentCancel,
    );
    lines.push(Line::from(vec![
        Span::raw("  "),
        confirm,
        Span::raw("  "),
        cancel,
    ]));
    frame.render_widget(Paragraph::new(lines), inner);
}

pub fn render_connect_login_view(
    frame: &mut Frame<'_>,
    area: Rect,
    harness: &str,
    status: &HarnessLoginStatus,
    hit_map: &mut HitMap,
) {
    let block = panel_block(&format!("Harness Login · {harness}"), true);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let mut lines = vec![Line::raw("")];
    match status {
        HarnessLoginStatus::Pending => {
            lines.push(Line::raw("  Starting login flow..."));
        }
        HarnessLoginStatus::AwaitingUser { url, code, message } => {
            if let Some(url) = url {
                lines.push(Line::from(vec![
                    Span::styled("  URL:   ", accent_style()),
                    Span::styled(url.clone(), text_strong_style()),
                ]));
            }
            if let Some(code) = code {
                lines.push(Line::from(vec![
                    Span::styled("  Code:  ", ok_style()),
                    Span::styled(code.clone(), Style::default().add_modifier(Modifier::BOLD)),
                ]));
            }
            lines.push(Line::raw(""));
            lines.push(Line::from(Span::styled(
                format!("  {message}"),
                text_muted_style(),
            )));
        }
        HarnessLoginStatus::Succeeded { message } => {
            lines.push(Line::from(Span::styled(
                format!("  ✓ {message}"),
                ok_style(),
            )));
        }
        HarnessLoginStatus::Failed { message } => {
            lines.push(Line::from(Span::styled(
                format!("  × {message}"),
                err_style(),
            )));
        }
    }
    lines.push(Line::raw(""));
    let btn_y = inner.y + lines.len() as u16;
    let close = button_span("Close (Esc)", false, text_muted_color());
    let cw = close.content.as_ref().width() as u16;
    hit_map.push_target(
        Rect::new(inner.x + 2, btn_y, cw, 1),
        HitTarget::CloseOverlay,
    );
    lines.push(Line::from(vec![Span::raw("  "), close]));
    frame.render_widget(Paragraph::new(lines), inner);
}
