use acpc_core::RegistryResolution;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Wrap};

use crate::tui_app::background::PendingOpKind;
use crate::tui_app::overlay_state::{HarnessPane, SetupScreen, format_cmd_line};
use crate::tui_app::state::TuiState;
use crate::tui_app::theme::{
    SPINNER, accent_color, accent_style, ok_color, row_focus_bg, surface_bg, text_color,
    text_faint_color, text_muted_color, text_muted_style, tool_color, warn_color,
};
use crate::tui_app::ui_chrome::{
    DividerId, DividerMetrics, HitMap, HitTarget, ScrollZone, full_row, render_divider,
    render_scrollbar,
};

pub fn render_harnesses_step(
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
        let top_h = ((area.height as u32 * 48) / 100) as u16;
        let configured_area = Rect::new(area.x, area.y, area.width, top_h);
        let rule_y = area.y.saturating_add(top_h);
        let registry_area = Rect::new(
            area.x,
            rule_y.saturating_add(1),
            area.width,
            area.height.saturating_sub(top_h + 1),
        );
        render_configured_pane(frame, configured_area, state, setup, hit_map);
        if rule_y < area.y.saturating_add(area.height) {
            frame.render_widget(
                Paragraph::new(Span::styled(
                    "─".repeat(area.width as usize),
                    Style::default().fg(text_faint_color()),
                )),
                Rect::new(area.x, rule_y, area.width, 1),
            );
        }
        render_registry_pane(frame, registry_area, state, setup, hit_map);
    }
}

fn render_pane_header(frame: &mut Frame<'_>, area: Rect, title: &str, focused: bool) {
    frame.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled(
                if focused { "● " } else { "  " },
                Style::default()
                    .fg(if focused {
                        accent_color()
                    } else {
                        text_faint_color()
                    })
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                title.to_owned(),
                if focused {
                    accent_style().add_modifier(Modifier::BOLD)
                } else {
                    text_muted_style()
                },
            ),
        ])),
        area,
    );
}

fn render_configured_pane(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &TuiState,
    setup: &SetupScreen,
    hit_map: &mut HitMap,
) {
    let focused = setup.active_pane == HarnessPane::Configured;
    hit_map.push_scroll_zone(area, ScrollZone::SetupLeft);
    render_pane_header(
        frame,
        Rect::new(area.x, area.y, area.width, 1),
        "Configured",
        focused,
    );
    let inner = Rect::new(
        area.x,
        area.y + 1,
        area.width,
        area.height.saturating_sub(1),
    );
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
            tool_color(),
            text_faint_color(),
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
        full_row(
            sync_sel,
            content_w,
            &sync_label,
            "[s]",
            accent_color(),
            text_faint_color(),
        ),
        HitTarget::SetupSyncRegistry,
    ));

    if setup.configured.is_empty() {
        rows.push((
            Line::from(Span::styled(
                "  No harnesses configured. Press n to add one or s to sync registry.",
                Style::default().fg(text_faint_color()),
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
                    if is_lead { ok_color() } else { text_color() },
                    text_muted_color(),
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
    hit_map.push_scroll_zone(area, ScrollZone::SetupRight);
    let title = match setup.registry_synced_at_ms {
        Some(_) => format!("ACP Registry ({})", setup.registry_agents.len()),
        None => "ACP Registry".to_owned(),
    };
    render_pane_header(
        frame,
        Rect::new(area.x, area.y, area.width, 1),
        &title,
        focused,
    );
    let inner = Rect::new(
        area.x,
        area.y + 1,
        area.width,
        area.height.saturating_sub(1),
    );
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
        row_focus_bg()
    } else {
        surface_bg()
    };
    let mut filter_spans = vec![Span::styled(
        " Filter (/): ",
        Style::default()
            .fg(if setup.filtering {
                accent_color()
            } else {
                text_muted_color()
            })
            .bg(filter_bg)
            .add_modifier(Modifier::BOLD),
    )];
    filter_spans.extend(setup.filter.render_spans(
        setup.filtering,
        "type to filter synced agents...",
        false,
        inner.width.saturating_sub(13) as usize,
        filter_bg,
    ));
    frame.render_widget(Paragraph::new(Line::from(filter_spans)), filter_area);
    if setup.filtering {
        let cursor_x = filter_area.x.saturating_add(
            13 + setup
                .filter
                .cursor_visual_col(filter_area.width.saturating_sub(13) as usize)
                as u16,
        );
        if cursor_x < filter_area.x.saturating_add(filter_area.width) {
            frame.set_cursor_position((cursor_x, filter_area.y));
        }
    }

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
                Style::default().fg(text_faint_color()),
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
                ("[PATH]", format_cmd_line(command, args), ok_color())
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
                (tag, format_cmd_line(command, args), warn_color())
            }
            RegistryResolution::Unavailable {
                expected_binary, ..
            } => {
                let info = expected_binary
                    .as_deref()
                    .map(|bin| format!("install '{bin}'"))
                    .or_else(|| agent.website.clone())
                    .unwrap_or_else(|| "manual setup".to_owned());
                ("[manual]", info, text_faint_color())
            }
        };
        lines.push(full_row(
            selected,
            content_w,
            &format!("+ {} {badge}", agent.id),
            &format!("{} · {detail}", agent.name),
            color,
            text_muted_color(),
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
