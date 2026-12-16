use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Wrap};
use unicode_width::UnicodeWidthStr;

use crate::tui_app::background::PendingOpKind;
use crate::tui_app::overlay_state::{HarnessForm, HarnessFormSlot, RunnerConsent, format_cmd_line};
use crate::tui_app::state::TuiState;
use crate::tui_app::theme::{
    ACCENT, ERR_COLOR, OK_COLOR, ROW_FOCUS_BG, SPINNER, TEXT_FAINT, TEXT_MUTED, TEXT_STRONG,
    TOOL_COLOR, USER_COLOR, WARN_COLOR,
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
    let mut row_y = inner.y;

    let intro = if form.hint.is_empty() {
        "Enter command (e.g. `lh` or `codex-acp`). Bare commands auto-probe `<cmd> acp` then `<cmd>`."
    } else {
        form.hint.trim_start()
    };
    lines.push(Line::from(Span::styled(
        format!("  {intro}"),
        Style::default().fg(TEXT_MUTED),
    )));
    lines.push(Line::raw(""));
    row_y += 2;

    let derived = form.derived_id();
    let cmd_focused = focused_slot == HarnessFormSlot::CommandLine;
    let cmd_bg = if cmd_focused {
        ROW_FOCUS_BG
    } else {
        Color::Reset
    };
    let mut cmd_spans =
        form.command_line
            .render_spans(cmd_focused, "e.g. lh or codex-acp", false, field_w, cmd_bg);
    if !derived.is_empty() {
        cmd_spans.push(Span::styled(
            format!("  → id: {derived}"),
            Style::default().fg(OK_COLOR).bg(cmd_bg),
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
    hit_map.push_target(
        Rect::new(inner.x, row_y, inner.width, 1),
        HitTarget::FormField(0),
    );
    row_y += 1;

    let model_focused = focused_slot == HarnessFormSlot::DefaultModel;
    let model_bg = if model_focused {
        ROW_FOCUS_BG
    } else {
        Color::Reset
    };
    let model_hint = if !form.probed_models.is_empty() {
        format!("Enter to pick ({} discovered)", form.probed_models.len())
    } else {
        "optional · Ctrl+T probes models".to_owned()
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
    hit_map.push_target(
        Rect::new(inner.x, row_y, inner.width, 1),
        HitTarget::FormField(1),
    );
    row_y += 1;

    lines.push(Line::raw(""));
    row_y += 1;

    let adv_focused = focused_slot == HarnessFormSlot::ToggleAdvanced;
    let adv_arrow = if form.show_advanced { "▾" } else { "▸" };
    lines.push(full_row(
        adv_focused,
        w,
        &format!("{adv_arrow} Advanced options (ID override, env, login, consumer-sub)"),
        "Space/Enter toggle",
        TOOL_COLOR,
        TEXT_FAINT,
    ));
    hit_map.push_target(
        Rect::new(inner.x, row_y, inner.width, 1),
        HitTarget::FormToggleAdvanced,
    );
    row_y += 1;

    if form.show_advanced {
        let id_focused = focused_slot == HarnessFormSlot::IdOverride;
        let id_bg = if id_focused {
            ROW_FOCUS_BG
        } else {
            Color::Reset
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
        hit_map.push_target(
            Rect::new(inner.x, row_y, inner.width, 1),
            HitTarget::FormField(2),
        );
        row_y += 1;

        let env_focused = focused_slot == HarnessFormSlot::Env;
        let env_bg = if env_focused {
            ROW_FOCUS_BG
        } else {
            Color::Reset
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
        hit_map.push_target(
            Rect::new(inner.x, row_y, inner.width, 1),
            HitTarget::FormField(3),
        );
        row_y += 1;

        let login_focused = focused_slot == HarnessFormSlot::Login;
        let login_bg = if login_focused {
            ROW_FOCUS_BG
        } else {
            Color::Reset
        };
        lines.push(styled_field_row(
            login_focused,
            w,
            "Login command",
            18,
            form.login.render_spans(
                login_focused,
                "optional CLI command for /login (e.g. claude login)",
                false,
                field_w,
                login_bg,
            ),
            "",
        ));
        hit_map.push_target(
            Rect::new(inner.x, row_y, inner.width, 1),
            HitTarget::FormField(4),
        );
        row_y += 1;

        let sub_focused = focused_slot == HarnessFormSlot::ConsumerSub;
        let sub_bg = if sub_focused {
            ROW_FOCUS_BG
        } else {
            Color::Reset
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
                        WARN_COLOR
                    } else {
                        TEXT_MUTED
                    })
                    .bg(sub_bg),
            )],
            "Space toggle",
        ));
        hit_map.push_target(
            Rect::new(inner.x, row_y, inner.width, 1),
            HitTarget::FormField(5),
        );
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
        TOOL_COLOR,
    );
    let save_label = if matches!(state.pending_op_kind(), Some(PendingOpKind::SavingHarness)) {
        let spin = SPINNER[(state.tick as usize) % SPINNER.len()];
        format!("{spin} Saving...")
    } else {
        "Save".to_owned()
    };
    let save_span = button_span(&save_label, focused_slot == HarnessFormSlot::Save, ACCENT);
    let cancel_span = button_span(
        "Cancel",
        focused_slot == HarnessFormSlot::Cancel,
        TEXT_MUTED,
    );
    let probe_w = probe_span.content.as_ref().width() as u16;
    let save_w = save_span.content.as_ref().width() as u16;
    let cancel_w = cancel_span.content.as_ref().width() as u16;
    let x0 = inner.x + 2;
    hit_map.push_target(Rect::new(x0, row_y, probe_w, 1), HitTarget::FormProbeButton);
    hit_map.push_target(
        Rect::new(x0 + probe_w + 2, row_y, save_w, 1),
        HitTarget::FormSaveButton,
    );
    hit_map.push_target(
        Rect::new(x0 + probe_w + save_w + 4, row_y, cancel_w, 1),
        HitTarget::FormCancelButton,
    );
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
            Ok(summary) => (format!("  ✓ {summary}"), OK_COLOR),
            Err(err) => (format!("  ✗ {err}"), ERR_COLOR),
        };
        lines.push(Line::from(Span::styled(msg, Style::default().fg(color))));
    }
    if !form.error.is_empty() {
        lines.push(Line::raw(""));
        lines.push(Line::from(Span::styled(
            format!("  ✗ {}", form.error),
            Style::default().fg(ERR_COLOR),
        )));
    }
    frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), inner);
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
            Style::default()
                .fg(TEXT_STRONG)
                .add_modifier(Modifier::BOLD),
        )),
        Line::raw(""),
        Line::from(Span::styled(
            format!(
                "  Adding it configures {} to download and execute package '{}':",
                consent.runner, consent.package
            ),
            Style::default().fg(WARN_COLOR),
        )),
        Line::from(vec![
            Span::styled("  Command: ", Style::default().fg(TEXT_MUTED)),
            Span::styled(cmd, Style::default().fg(USER_COLOR)),
        ]),
    ];
    if !consent.runner_available {
        lines.push(Line::raw(""));
        lines.push(Line::from(Span::styled(
            format!("  Warning: '{}' was not found on PATH.", consent.runner),
            Style::default().fg(ERR_COLOR),
        )));
    }
    lines.push(Line::raw(""));
    let btn_y = inner.y + lines.len() as u16;
    let confirm = button_span("Confirm & Add (y)", true, ACCENT);
    let cancel = button_span("Cancel (n)", false, TEXT_MUTED);
    let cw = confirm.content.as_ref().width() as u16;
    let nw = cancel.content.as_ref().width() as u16;
    hit_map.push_target(
        Rect::new(inner.x + 2, btn_y, cw, 1),
        HitTarget::SetupConsentConfirm,
    );
    hit_map.push_target(
        Rect::new(inner.x + 4 + cw, btn_y, nw, 1),
        HitTarget::SetupConsentCancel,
    );
    lines.push(Line::from(vec![
        Span::raw("  "),
        confirm,
        Span::raw("  "),
        cancel,
    ]));
    frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), inner);
}
