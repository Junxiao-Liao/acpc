use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use unicode_width::UnicodeWidthStr;

use crate::tui_app::overlay_state::{SetupScreen, SetupStep};
use crate::tui_app::setup_harnesses_render::render_harnesses_step;
use crate::tui_app::setup_models_render::render_models_step;
use crate::tui_app::setup_steps_render::{render_consent_view, render_harness_form_view};
use crate::tui_app::setup_tiers_render::render_tiers_step;
use crate::tui_app::state::{ToastKind, TuiState};
use crate::tui_app::theme::{
    SPINNER, accent_color, accent_style, err_color, ok_color, text_faint_color, text_muted_style,
    tool_color,
};
use crate::tui_app::ui_chrome::{HitMap, HitTarget, render_screen_chrome};

pub fn render_setup_screen(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &TuiState,
    setup: &SetupScreen,
    hit_map: &mut HitMap,
) {
    let breadcrumbs = [
        "acpc",
        if setup.first_run { "Setup" } else { "Config" },
        setup.step.label(),
    ];
    let mut right_spans = Vec::new();
    if setup.loading {
        let spin = SPINNER[(state.tick as usize) % SPINNER.len()];
        right_spans.push(Span::styled(
            format!("{spin} Loading setup... "),
            accent_style().add_modifier(Modifier::BOLD),
        ));
    } else if let Some(toast) = state
        .toast
        .as_ref()
        .filter(|toast| toast.message != setup.status)
    {
        let color = match toast.kind {
            ToastKind::Info => tool_color(),
            ToastKind::Success => ok_color(),
            ToastKind::Error => err_color(),
        };
        right_spans.push(Span::styled(
            format!("{} ", toast.message),
            Style::default().fg(color),
        ));
    } else if !setup.configured.is_empty() {
        right_spans.push(Span::styled(
            format!(
                "{} harness(es) · {} ",
                setup.configured.len(),
                setup.tier_mode.label()
            ),
            text_muted_style(),
        ));
    }

    let hints = build_setup_hints(setup);
    let body = render_screen_chrome(frame, area, &breadcrumbs, right_spans, &hints, hit_map);
    if body.height < 4 || body.width < 20 {
        return;
    }

    let sections = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Min(3),
            Constraint::Length(u16::from(!setup.status.is_empty())),
        ])
        .split(body);

    let strip_h = sections[0].height.saturating_add(sections[1].height);
    if strip_h > 0 {
        render_step_strip(
            frame,
            Rect::new(sections[0].x, sections[0].y, sections[0].width, strip_h),
            setup,
            hit_map,
        );
    }

    if let Some(consent) = &setup.pending_consent {
        render_consent_view(frame, sections[2], consent, hit_map);
    } else if let Some(form) = &setup.form {
        render_harness_form_view(frame, sections[2], state, form, hit_map);
    } else {
        match setup.step {
            SetupStep::Harnesses => {
                render_harnesses_step(frame, sections[2], state, setup, hit_map);
            }
            SetupStep::Tiers => {
                render_tiers_step(frame, sections[2], state, setup, hit_map);
            }
            SetupStep::Models => {
                render_models_step(frame, sections[2], state, setup, hit_map);
            }
        }
    }

    if !setup.status.is_empty() && sections[3].height > 0 {
        let color = if setup.status_is_error {
            err_color()
        } else {
            ok_color()
        };
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                format!("  {}", setup.status),
                Style::default().fg(color),
            ))),
            sections[3],
        );
    }
}

fn build_setup_hints(setup: &SetupScreen) -> Vec<(&'static str, &'static str, Option<HitTarget>)> {
    if setup.pending_consent.is_some() {
        return vec![
            ("Enter/y", "confirm", Some(HitTarget::SetupConsentConfirm)),
            ("Esc/n", "cancel", Some(HitTarget::SetupConsentCancel)),
        ];
    }
    if setup.form.is_some() {
        return vec![
            ("↑↓", "move", None),
            ("←→", "cursor/button", None),
            ("Enter", "next/save", Some(HitTarget::FormSaveButton)),
            ("Esc", "cancel", Some(HitTarget::FormCancelButton)),
        ];
    }
    vec![
        (
            "Tab",
            "tabs",
            Some(HitTarget::SetupStep((setup.step.index() + 1) % 3)),
        ),
        ("↑↓", "move", None),
        ("←→", "pane/value", None),
        ("Enter", "select", None),
        ("Esc", "close", Some(HitTarget::CloseOverlay)),
    ]
}

fn render_step_strip(frame: &mut Frame<'_>, area: Rect, setup: &SetupScreen, hit_map: &mut HitMap) {
    if area.height < 2 {
        return;
    }
    let mut spans = vec![Span::raw("  ")];
    let mut underlines = vec![Span::raw("  ")];
    let mut col = area.x + 2;
    for step in SetupStep::ALL {
        let active = setup.step == *step;
        let label = format!(" {} ", step.label());
        let w = label.width() as u16;
        hit_map.push_target(
            Rect::new(col, area.y, w, 1),
            HitTarget::SetupStep(step.index()),
        );
        spans.push(Span::styled(
            label.clone(),
            if active {
                accent_style().add_modifier(Modifier::BOLD)
            } else {
                text_muted_style()
            },
        ));
        spans.push(Span::raw("  "));
        underlines.push(Span::styled(
            if active {
                "━".repeat(label.width())
            } else {
                " ".repeat(label.width())
            },
            accent_style(),
        ));
        underlines.push(Span::raw("  "));
        col = col.saturating_add(w + 2);
    }

    let can_start = !setup.configured.is_empty();
    let dirty = !setup.first_run && setup.tiers_dirty();
    let cta_label = if setup.first_run {
        if can_start {
            " Start Session ".to_owned()
        } else {
            " Add ≥1 harness to start ".to_owned()
        }
    } else if dirty {
        " Save & Close ".to_owned()
    } else {
        " Close ".to_owned()
    };
    let mut trailing_w = 0u16;
    let mut trailing: Vec<Span<'static>> = Vec::new();
    if dirty {
        let badge = " ● unsaved ";
        trailing_w += badge.width() as u16;
        trailing.push(Span::styled(
            badge,
            accent_style().add_modifier(Modifier::BOLD),
        ));
    }
    let cta_w = cta_label.width() as u16;
    trailing_w += cta_w + 1;
    let right_x = area.x + area.width.saturating_sub(trailing_w);
    if right_x > col + 1 {
        let pad = (right_x - col) as usize;
        spans.push(Span::raw(" ".repeat(pad)));
        spans.extend(trailing);
        let cta_style = if setup.first_run {
            if can_start {
                Style::default()
                    .fg(crate::tui_app::theme::on_accent_color())
                    .bg(ok_color())
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(text_faint_color())
            }
        } else if dirty {
            Style::default()
                .fg(crate::tui_app::theme::on_accent_color())
                .bg(accent_color())
                .add_modifier(Modifier::BOLD)
        } else {
            text_muted_style()
        };
        spans.push(Span::styled(cta_label, cta_style));
        if can_start {
            hit_map.push_target(
                Rect::new(
                    area.x + area.width.saturating_sub(cta_w + 1),
                    area.y,
                    cta_w,
                    1,
                ),
                HitTarget::SetupStartSession,
            );
        }
    }
    frame.render_widget(
        Paragraph::new(Line::from(spans)),
        Rect::new(area.x, area.y, area.width, 1),
    );
    frame.render_widget(
        Paragraph::new(Line::from(underlines)),
        Rect::new(area.x, area.y + 1, area.width, 1),
    );
}
