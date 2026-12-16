use acpc_core::RegistryResolution;
use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Wrap};
use unicode_width::UnicodeWidthStr;

use crate::tui_app::background::PendingOpKind;
use crate::tui_app::overlay_state::{HarnessPane, SetupScreen, SetupStep, format_cmd_line};
use crate::tui_app::setup_models_render::render_models_step;
use crate::tui_app::setup_steps_render::{render_consent_view, render_harness_form_view};
use crate::tui_app::setup_tiers_render::render_tiers_step;
use crate::tui_app::state::{ToastKind, TuiState};
use crate::tui_app::theme::{
    ACCENT, ERR_COLOR, OK_COLOR, ROW_FOCUS_BG, SPINNER, SURFACE_RAISED, TEXT, TEXT_FAINT,
    TEXT_MUTED, TOOL_COLOR, WARN_COLOR,
};
use crate::tui_app::ui_chrome::{
    DividerId, DividerMetrics, HitMap, HitTarget, ScrollZone, full_row, panel_block,
    render_divider, render_screen_chrome, render_scrollbar,
};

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
            Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
        ));
    } else if let Some(toast) = &state.toast {
        let color = match toast.kind {
            ToastKind::Info => TOOL_COLOR,
            ToastKind::Success => OK_COLOR,
            ToastKind::Error => ERR_COLOR,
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
            Style::default().fg(TEXT_MUTED),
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

    render_step_strip(frame, sections[0], setup, hit_map);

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
            ERR_COLOR
        } else {
            OK_COLOR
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

fn build_setup_hints(setup: &SetupScreen) -> Vec<(&'static str, &'static str, HitTarget)> {
    if setup.pending_consent.is_some() {
        return vec![
            ("Enter/y", "confirm", HitTarget::SetupConsentConfirm),
            ("Esc/n", "cancel", HitTarget::SetupConsentCancel),
        ];
    }
    if setup.form.is_some() {
        return vec![
            ("Tab/↑↓", "field", HitTarget::ActionHint("next")),
            ("Ctrl+T", "probe", HitTarget::FormProbeButton),
            ("Enter", "next/save", HitTarget::FormSaveButton),
            ("Esc", "back", HitTarget::FormCancelButton),
        ];
    }
    match setup.step {
        SetupStep::Harnesses => vec![
            ("1-3 / []", "steps", HitTarget::SetupStep(1)),
            ("Tab", "pane", HitTarget::ActionHint("pane")),
            ("n", "add", HitTarget::SetupAddCustom),
            ("s", "sync", HitTarget::SetupSyncRegistry),
            ("/", "filter", HitTarget::SetupFilterInput),
            ("t", "probe", HitTarget::ActionHint("probe")),
            ("m", "model", HitTarget::ActionHint("model")),
            ("e", "edit", HitTarget::ActionHint("edit")),
            ("d", "del", HitTarget::ActionHint("delete")),
            ("Ctrl+Enter", "start", HitTarget::SetupStartSession),
        ],
        SetupStep::Tiers => {
            if setup.tier_dropdown.is_some() {
                vec![
                    ("↑↓", "select", HitTarget::ActionHint("next")),
                    ("Enter", "choose", HitTarget::ActionHint("choose")),
                    ("Esc", "close list", HitTarget::ActionHint("cancel")),
                ]
            } else {
                vec![
                    ("1-3 / []", "steps", HitTarget::SetupStep(2)),
                    ("↑↓", "row", HitTarget::ActionHint("next")),
                    ("←→", "switch", HitTarget::ActionHint("cycle")),
                    ("Enter", "list / save", HitTarget::FusionAction("save")),
                    (
                        "Esc",
                        if setup.first_run { "quit" } else { "close" },
                        HitTarget::CloseOverlay,
                    ),
                ]
            }
        }
        SetupStep::Models => vec![
            ("1-3 / []", "steps", HitTarget::SetupStep(0)),
            ("↑↓", "row", HitTarget::ActionHint("next")),
            ("Enter", "pick", HitTarget::ActionHint("pick")),
            ("p", "probe", HitTarget::ActionHint("probe")),
            ("Ctrl+Enter", "start", HitTarget::SetupStartSession),
            (
                "Esc",
                if setup.first_run { "quit" } else { "close" },
                HitTarget::CloseOverlay,
            ),
        ],
    }
}

fn render_step_strip(frame: &mut Frame<'_>, area: Rect, setup: &SetupScreen, hit_map: &mut HitMap) {
    let mut spans = vec![Span::raw("  ")];
    let mut col = area.x + 2;
    for step in SetupStep::ALL {
        let active = setup.step == *step;
        let label = format!(" {} ", step.label());
        let w = label.width() as u16;
        let style = if active {
            Style::default()
                .fg(Color::Black)
                .bg(ACCENT)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(TEXT_MUTED).bg(SURFACE_RAISED)
        };
        hit_map.push_target(
            Rect::new(col, area.y, w, 1),
            HitTarget::SetupStep(step.index()),
        );
        spans.push(Span::styled(label, style));
        spans.push(Span::raw("  "));
        col = col.saturating_add(w + 2);
    }

    let can_start = !setup.configured.is_empty();
    let cta_label = if setup.first_run {
        if can_start {
            " ▶ Start Session "
        } else {
            " Add ≥1 harness to start "
        }
    } else {
        " ✓ Done "
    };
    let cta_w = cta_label.width() as u16;
    let right_x = area.x + area.width.saturating_sub(cta_w + 1);
    if right_x > col + 1 {
        let pad = (right_x - col) as usize;
        spans.push(Span::raw(" ".repeat(pad)));
        let cta_style = if can_start {
            Style::default()
                .fg(Color::Black)
                .bg(OK_COLOR)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(TEXT_FAINT).bg(SURFACE_RAISED)
        };
        spans.push(Span::styled(cta_label, cta_style));
        if can_start {
            hit_map.push_target(
                Rect::new(right_x, area.y, cta_w, 1),
                HitTarget::SetupStartSession,
            );
        }
    }
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}

fn render_harnesses_step(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &TuiState,
    setup: &SetupScreen,
    hit_map: &mut HitMap,
) {
    if area.width >= 92 {
        let pct = state.setup_split_pct.clamp(30, 70);
        let left_w = ((area.width as u32 * pct as u32) / 100).max(28) as u16;
        let divider_x = area.x + left_w;
        let right_w = area.width.saturating_sub(left_w + 1);
        let left_area = Rect::new(area.x, area.y, left_w, area.height);
        let div_area = Rect::new(divider_x, area.y, 1, area.height);
        let right_area = Rect::new(divider_x + 1, area.y, right_w, area.height);

        render_configured_pane(frame, left_area, state, setup, hit_map);
        let div_active = state.active_divider_drag == Some(DividerId::SetupSplit);
        render_divider(frame, div_area, div_active);
        hit_map.push_divider(DividerMetrics {
            id: DividerId::SetupSplit,
            rect: div_area,
            container: area,
        });
        render_registry_pane(frame, right_area, state, setup, hit_map);
    } else {
        let rows = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Percentage(48), Constraint::Percentage(52)])
            .split(area);
        render_configured_pane(frame, rows[0], state, setup, hit_map);
        render_registry_pane(frame, rows[1], state, setup, hit_map);
    }
}

fn render_configured_pane(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &TuiState,
    setup: &SetupScreen,
    hit_map: &mut HitMap,
) {
    let focused = setup.active_pane == HarnessPane::Configured;
    let block = panel_block("Harnesses", focused);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.height == 0 || inner.width < 8 {
        return;
    }
    hit_map.push_scroll_zone(inner, ScrollZone::SetupLeft);

    let content_w = inner.width.saturating_sub(1) as usize;
    let mut rows: Vec<(Line<'static>, HitTarget)> = Vec::new();

    let add_sel = focused && setup.left_selected == 0;
    rows.push((
        full_row(
            add_sel,
            content_w,
            "+ Add harness",
            "[n]",
            TOOL_COLOR,
            TEXT_FAINT,
        ),
        HitTarget::SetupAddCustom,
    ));

    let sync_sel = focused && setup.left_selected == 1;
    let sync_label = if matches!(
        state.pending_op_kind(),
        Some(PendingOpKind::SyncingRegistry)
    ) {
        let spin = SPINNER[(state.tick as usize) % SPINNER.len()];
        format!("{spin} Syncing ACP Registry...")
    } else if setup.registry_synced_at_ms.is_some() {
        "⟳ Refresh ACP Registry".to_owned()
    } else {
        "⟳ Sync ACP Registry".to_owned()
    };
    rows.push((
        full_row(sync_sel, content_w, &sync_label, "[s]", ACCENT, TEXT_FAINT),
        HitTarget::SetupSyncRegistry,
    ));

    if setup.configured.is_empty() {
        rows.push((
            Line::from(Span::styled(
                "  No harnesses configured. Press n to add one or s to sync registry.",
                Style::default().fg(TEXT_FAINT),
            )),
            HitTarget::SetupAddCustom,
        ));
    } else {
        for (idx, (id, harness)) in setup.configured.iter().enumerate() {
            let sel = focused && setup.left_selected == idx + 2;
            let is_lead = setup.lead_harness == *id;
            let model_tag = harness
                .default_model()
                .map(|m| format!("model:{m}"))
                .unwrap_or_else(|| "model:default".to_owned());
            let cached_count = setup.harness_models.get(id).map(Vec::len).unwrap_or(0);
            let left = if is_lead {
                format!("{id} [lead]")
            } else {
                id.clone()
            };
            let cmd = format_cmd_line(&harness.command, &harness.args);
            let probing = matches!(
                state.pending_op_kind(),
                Some(PendingOpKind::ProbingHarness(probing_id)) if probing_id == id
            );
            let mut right = if cached_count > 0 {
                format!("{model_tag} ({cached_count}) · {cmd}")
            } else {
                format!("{model_tag} · {cmd}")
            };
            if probing {
                let spin = SPINNER[(state.tick as usize) % SPINNER.len()];
                right = format!("{spin} probing · {right}");
            }
            rows.push((
                full_row(
                    sel,
                    content_w,
                    &left,
                    &right,
                    if is_lead { OK_COLOR } else { TEXT },
                    TEXT_MUTED,
                ),
                HitTarget::SetupConfiguredRow(idx),
            ));
        }
    }

    let view_h = inner.height as usize;
    let max_scroll = rows.len().saturating_sub(view_h);
    let mut scroll = setup.left_scroll.min(max_scroll);
    if focused {
        if setup.left_selected < scroll {
            scroll = setup.left_selected;
        } else if view_h > 0 && setup.left_selected >= scroll + view_h {
            scroll = (setup.left_selected + 1)
                .saturating_sub(view_h)
                .min(max_scroll);
        }
    }
    let visible_lines: Vec<Line<'static>> = rows
        .iter()
        .skip(scroll)
        .take(view_h)
        .enumerate()
        .map(|(offset, (line, target))| {
            hit_map.push_target(
                Rect::new(
                    inner.x,
                    inner.y + offset as u16,
                    inner.width.saturating_sub(1),
                    1,
                ),
                target.clone(),
            );
            line.clone()
        })
        .collect();
    frame.render_widget(
        Paragraph::new(visible_lines),
        Rect::new(
            inner.x,
            inner.y,
            inner.width.saturating_sub(1),
            inner.height,
        ),
    );
    if let Some(sb) = render_scrollbar(
        frame,
        inner,
        rows.len(),
        view_h,
        scroll,
        state.active_scrollbar_drag == Some(ScrollZone::SetupLeft),
    ) {
        hit_map.push_scrollbar(ScrollZone::SetupLeft, sb);
    }
}

fn render_registry_pane(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &TuiState,
    setup: &SetupScreen,
    hit_map: &mut HitMap,
) {
    let focused = setup.active_pane == HarnessPane::Registry;
    let title = match setup.registry_synced_at_ms {
        Some(_) => format!("ACP Registry ({})", setup.registry_agents.len()),
        None => "ACP Registry".to_owned(),
    };
    let block = panel_block(&title, focused);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.height < 2 || inner.width < 8 {
        return;
    }

    let filter_area = Rect::new(inner.x, inner.y, inner.width, 1);
    let list_area = Rect::new(
        inner.x,
        inner.y + 1,
        inner.width,
        inner.height.saturating_sub(1),
    );
    hit_map.push_target(filter_area, HitTarget::SetupFilterInput);
    hit_map.push_scroll_zone(list_area, ScrollZone::SetupRight);

    let filter_bg = if setup.filtering {
        ROW_FOCUS_BG
    } else {
        SURFACE_RAISED
    };
    let mut filter_spans = vec![Span::styled(
        " Filter (/): ",
        Style::default()
            .fg(if setup.filtering { ACCENT } else { TEXT_MUTED })
            .bg(filter_bg)
            .add_modifier(Modifier::BOLD),
    )];
    filter_spans.extend(setup.filter.render_spans(
        setup.filtering,
        "type to filter synced agents...",
        false,
        inner.width.saturating_sub(14) as usize,
        filter_bg,
    ));
    frame.render_widget(Paragraph::new(Line::from(filter_spans)), filter_area);

    let reg_list = setup.filtered_registry();
    if reg_list.is_empty() {
        let msg = if matches!(
            state.pending_op_kind(),
            Some(PendingOpKind::SyncingRegistry)
        ) {
            let spin = SPINNER[(state.tick as usize) % SPINNER.len()];
            format!("  {spin} Syncing ACP Registry...")
        } else if setup.registry_synced_at_ms.is_none() {
            "  Not synced. Press s to fetch registry.".to_owned()
        } else if setup.filter.is_empty() {
            "  All registry agents are configured.".to_owned()
        } else {
            format!("  No agents match '{}'.", setup.filter.value())
        };
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                msg,
                Style::default().fg(TEXT_FAINT),
            )))
            .wrap(Wrap { trim: false }),
            list_area,
        );
        return;
    }

    let view_h = list_area.height as usize;
    let content_w = list_area.width.saturating_sub(1) as usize;
    let max_scroll = reg_list.len().saturating_sub(view_h);
    let mut scroll = setup.right_scroll.min(max_scroll);
    if focused && !setup.filtering {
        if setup.right_selected < scroll {
            scroll = setup.right_selected;
        } else if view_h > 0 && setup.right_selected >= scroll + view_h {
            scroll = (setup.right_selected + 1)
                .saturating_sub(view_h)
                .min(max_scroll);
        }
    }
    let mut lines = Vec::with_capacity(view_h);
    for (offset, agent) in reg_list.iter().skip(scroll).take(view_h).enumerate() {
        let abs_idx = scroll + offset;
        let selected = focused && !setup.filtering && abs_idx == setup.right_selected;
        let (badge, detail, color) = match &agent.resolution {
            RegistryResolution::LocalBinary { command, args } => {
                ("[PATH]", format_cmd_line(command, args), OK_COLOR)
            }
            RegistryResolution::PackageRunner {
                runner,
                runner_available,
                command,
                args,
                ..
            } => {
                let tag = match (runner.as_str(), *runner_available) {
                    ("uvx", true) => "[uvx]",
                    ("uvx", false) => "[uvx missing]",
                    (_, true) => "[npx]",
                    (_, false) => "[npx missing]",
                };
                (tag, format_cmd_line(command, args), WARN_COLOR)
            }
            RegistryResolution::Unavailable {
                expected_binary, ..
            } => {
                let info = expected_binary
                    .as_deref()
                    .map(|bin| format!("install '{bin}'"))
                    .or_else(|| agent.website.clone())
                    .unwrap_or_else(|| "manual setup".to_owned());
                ("[manual]", info, TEXT_FAINT)
            }
        };
        lines.push(full_row(
            selected,
            content_w,
            &format!("+ {} {badge}", agent.id),
            &format!("{} · {detail}", agent.name),
            color,
            TEXT_MUTED,
        ));
        hit_map.push_target(
            Rect::new(
                list_area.x,
                list_area.y + offset as u16,
                list_area.width.saturating_sub(1),
                1,
            ),
            HitTarget::SetupRegistryRow(abs_idx),
        );
    }
    frame.render_widget(
        Paragraph::new(lines),
        Rect::new(
            list_area.x,
            list_area.y,
            list_area.width.saturating_sub(1),
            list_area.height,
        ),
    );
    if let Some(sb) = render_scrollbar(
        frame,
        list_area,
        reg_list.len(),
        view_h,
        scroll,
        state.active_scrollbar_drag == Some(ScrollZone::SetupRight),
    ) {
        hit_map.push_scrollbar(ScrollZone::SetupRight, sb);
    }
}
