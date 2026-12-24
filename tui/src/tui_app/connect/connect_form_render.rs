use acpc_protocol::capabilities::HarnessLoginStatus;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use rust_i18n::t;
use unicode_width::UnicodeWidthStr;

use crate::strings::{app, connect};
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
        Some(id) => t!(connect::FORM_TITLE_EDIT, id = id).into_owned(),
        None => t!(connect::FORM_TITLE_ADD).into_owned(),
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

    let fallback_intro = t!(connect::FORM_INTRO);
    let intro = if form.hint.is_empty() {
        fallback_intro.as_ref()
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
    let mut cmd_spans = form.command_line.render_spans(
        cmd_focused,
        t!(connect::FORM_COMMAND_PLACEHOLDER).as_ref(),
        false,
        field_w,
        cmd_bg,
    );
    if !derived.is_empty() {
        cmd_spans.push(Span::styled(
            t!(connect::FORM_DERIVED_ID, id = derived),
            ok_style().bg(cmd_bg),
        ));
    }
    let required_hint = t!(connect::FORM_REQUIRED);
    lines.push(styled_field_row(
        cmd_focused,
        w,
        t!(connect::FORM_FIELD_COMMAND).as_ref(),
        18,
        cmd_spans,
        if derived.is_empty() {
            required_hint.as_ref()
        } else {
            ""
        },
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
        t!(
            connect::FORM_PICK_DISCOVERED,
            count = form.probed_models.len()
        )
        .into_owned()
    } else {
        t!(connect::FORM_MODEL_HINT).into_owned()
    };
    let model_spans = form.default_model.render_spans(
        model_focused,
        t!(connect::FORM_MODEL_PLACEHOLDER).as_ref(),
        false,
        field_w,
        model_bg,
    );
    lines.push(styled_field_row(
        model_focused,
        w,
        t!(connect::FORM_FIELD_DEFAULT_MODEL).as_ref(),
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
        t!(connect::FORM_FIELD_LOGIN).as_ref(),
        18,
        form.login.render_spans(
            login_focused,
            t!(connect::FORM_LOGIN_PLACEHOLDER).as_ref(),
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
        &format!("{adv_arrow} {}", t!(connect::FORM_ADVANCED_OPTIONS)),
        t!(connect::FORM_TOGGLE_HINT).as_ref(),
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
            t!(connect::FORM_FIELD_HARNESS_ID).as_ref(),
            18,
            form.id_override.render_spans(
                id_focused,
                t!(connect::FORM_ID_AUTO, id = derived).as_ref(),
                false,
                field_w,
                id_bg,
            ),
            t!(connect::FORM_ID_HINT).as_ref(),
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
            t!(connect::FORM_FIELD_ENVIRONMENT).as_ref(),
            18,
            form.env.render_spans(
                env_focused,
                t!(connect::FORM_ENV_PLACEHOLDER).as_ref(),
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
            t!(connect::FORM_CONSUMER_YES)
        } else {
            t!(connect::FORM_CONSUMER_NO)
        };
        lines.push(styled_field_row(
            sub_focused,
            w,
            t!(connect::FORM_FIELD_CONSUMER_SUB).as_ref(),
            18,
            vec![Span::styled(
                sub_text,
                Style::default()
                    .fg(if form.consumer_subscription {
                        warn_color()
                    } else {
                        text_muted_color()
                    })
                    .bg(sub_bg),
            )],
            t!(connect::FORM_CONSUMER_TOGGLE_HINT).as_ref(),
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
        let spin = SPINNER[(state.viewport.tick as usize) % SPINNER.len()];
        t!(app::PROBING, spin = spin).into_owned()
    } else {
        t!(app::PROBE).into_owned()
    };
    let probe_span = button_span(
        &probe_label,
        focused_slot == HarnessFormSlot::Probe,
        tool_color(),
    );
    let save_label = if matches!(state.pending_op_kind(), Some(PendingOpKind::SavingHarness)) {
        let spin = SPINNER[(state.viewport.tick as usize) % SPINNER.len()];
        t!(connect::FORM_SAVING, spin = spin).into_owned()
    } else {
        t!(app::SAVE).into_owned()
    };
    let save_span = button_span(
        &save_label,
        focused_slot == HarnessFormSlot::Save,
        accent_color(),
    );
    let cancel_span = button_span(
        t!(app::CANCEL).as_ref(),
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
        t!(connect::CONSENT_TITLE, runner = consent.runner).as_ref(),
        true,
    );
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let cmd = format_cmd_line(&consent.command, &consent.args);
    let mut lines = vec![
        Line::raw(""),
        Line::from(Span::styled(
            t!(
                connect::CONSENT_NOT_FOUND,
                id = consent.id,
                name = consent.name
            ),
            text_strong_style().add_modifier(Modifier::BOLD),
        )),
        Line::raw(""),
        Line::from(Span::styled(
            t!(
                connect::CONSENT_PACKAGE_NOTICE,
                runner = consent.runner,
                package = consent.package
            ),
            warn_style(),
        )),
        Line::from(vec![
            Span::styled(t!(connect::CONSENT_COMMAND_LABEL), text_muted_style()),
            Span::styled(cmd, Style::default().fg(user_color())),
        ]),
    ];
    if !consent.runner_available {
        lines.push(Line::raw(""));
        lines.push(Line::from(Span::styled(
            t!(connect::CONSENT_RUNNER_MISSING, runner = consent.runner),
            err_style(),
        )));
    }
    lines.push(Line::raw(""));
    let btn_y = inner.y + lines.len() as u16;
    let confirm = button_span(t!(connect::CONSENT_CONFIRM).as_ref(), true, accent_color());
    let cancel = button_span(
        t!(connect::CONSENT_CANCEL).as_ref(),
        false,
        text_muted_color(),
    );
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
    let block = panel_block(t!(connect::LOGIN_TITLE, harness = harness).as_ref(), true);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let mut lines = vec![Line::raw("")];
    match status {
        HarnessLoginStatus::Pending => {
            lines.push(Line::raw(t!(connect::LOGIN_STARTING)));
        }
        HarnessLoginStatus::AwaitingUser { url, code, message } => {
            if let Some(url) = url {
                lines.push(Line::from(vec![
                    Span::styled(t!(connect::LOGIN_URL_LABEL), accent_style()),
                    Span::styled(url.clone(), text_strong_style()),
                ]));
            }
            if let Some(code) = code {
                lines.push(Line::from(vec![
                    Span::styled(t!(connect::LOGIN_CODE_LABEL), ok_style()),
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
    let close = button_span(t!(connect::LOGIN_CLOSE).as_ref(), false, text_muted_color());
    let cw = close.content.as_ref().width() as u16;
    hit_map.push_target(
        Rect::new(inner.x + 2, btn_y, cw, 1),
        HitTarget::CloseOverlay,
    );
    lines.push(Line::from(vec![Span::raw("  "), close]));
    frame.render_widget(Paragraph::new(lines), inner);
}
