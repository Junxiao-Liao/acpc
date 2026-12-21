use acpc_core::{DelegationPolicy, TierMode};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use unicode_width::UnicodeWidthStr;

use crate::tui_app::background::PendingOpKind;
use crate::tui_app::overlay_state::{SetupScreen, TierRow, format_cmd_line};
use crate::tui_app::state::TuiState;
use crate::tui_app::theme::{
    SPINNER, accent_color, ok_color, row_focus_bg, surface_bg, text_muted_color, text_muted_style,
    text_strong_color, text_strong_style, tool_color, warn_style,
};
use crate::tui_app::ui_chrome::{HitMap, HitTarget, button_span, panel_block, styled_field_row};

pub fn render_tiers_step(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &TuiState,
    setup: &SetupScreen,
    hit_map: &mut HitMap,
) {
    let block = panel_block("Tiers", true);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.height < 4 || inner.width < 20 {
        return;
    }
    if setup.configured.is_empty() {
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                "  Add at least one harness in Step 1 first.",
                warn_style(),
            ))),
            inner,
        );
        return;
    }

    let w = inner.width as usize;
    let mut lines: Vec<Line<'static>> = Vec::new();
    let mut row_y = 0usize;
    let tier_rows = setup.tier_rows();
    let focus_logical = tier_focus_logical_row(setup, &tier_rows);
    let total_logical = tier_total_logical_rows(setup, &tier_rows);
    let viewport = inner.height as usize;
    let max_scroll = total_logical.saturating_sub(viewport);
    let scroll = focus_logical
        .saturating_sub(viewport.saturating_sub(1))
        .min(max_scroll);

    for (idx, row) in tier_rows.iter().enumerate() {
        let focused = idx == setup.tier_focused && setup.tier_dropdown.is_none();
        let bg = if focused {
            row_focus_bg()
        } else {
            surface_bg()
        };
        match row {
            TierRow::Mode => {
                let wide = w >= 92;
                let cards = [
                    (TierMode::Solo, "1-tier"),
                    (
                        TierMode::TwoTier,
                        if wide {
                            "2-tier (Lead → Worker)"
                        } else {
                            "2-tier"
                        },
                    ),
                    (
                        TierMode::ThreeTier,
                        if wide {
                            "3-tier (Lead → Middle → Worker)"
                        } else {
                            "3-tier"
                        },
                    ),
                ];
                let mut mode_spans = Vec::new();
                let mut cx = inner.x + 2 + 16;
                for (card_idx, (mode, label)) in cards.iter().enumerate() {
                    let active = setup.tier_mode == *mode;
                    let text = format!(" {label} ");
                    let cw = text.width() as u16;
                    let style = if active && focused {
                        Style::default()
                            .fg(crate::tui_app::theme::on_accent_color())
                            .bg(accent_color())
                            .add_modifier(Modifier::BOLD)
                    } else if active {
                        Style::default()
                            .fg(accent_color())
                            .bg(surface_bg())
                            .add_modifier(Modifier::BOLD)
                    } else {
                        text_muted_style().bg(surface_bg())
                    };
                    if let Some(rect) =
                        visible_tier_row(inner, row_y, scroll).map(|y| Rect::new(cx, y, cw, 1))
                    {
                        hit_map.push_target(rect, HitTarget::TierCard(card_idx));
                    }
                    mode_spans.push(Span::styled(text, style));
                    mode_spans.push(Span::styled(" ", Style::default().bg(bg)));
                    cx = cx.saturating_add(cw + 1);
                }
                lines.push(styled_field_row(
                    focused,
                    w,
                    "Mode",
                    16,
                    mode_spans,
                    if focused { "←→ switch" } else { "" },
                ));
                lines.push(Line::raw(""));
                row_y += 2;
            }
            TierRow::LeadHarness | TierRow::MiddleHarness | TierRow::WorkerHarness => {
                let (label, value, role_hint) = match row {
                    TierRow::LeadHarness => ("Lead", setup.lead_harness.as_str(), "lead"),
                    TierRow::MiddleHarness => ("Middle", setup.middle_harness.as_str(), "middle"),
                    _ => ("Worker", setup.worker_harness.as_str(), "worker"),
                };
                let dd_open = setup.tier_dropdown.is_some_and(|dd| dd.row == *row);
                let arrow = if dd_open { "▴" } else { "▾" };
                let row_bg = if focused || dd_open {
                    row_focus_bg()
                } else {
                    surface_bg()
                };
                let hint = if setup.configured.len() > 1 {
                    "←→ cycle · Enter list"
                } else {
                    role_hint
                };
                lines.push(styled_field_row(
                    focused || dd_open,
                    w,
                    label,
                    16,
                    vec![Span::styled(
                        format!("‹ {value} {arrow} ›"),
                        text_strong_style().bg(row_bg),
                    )],
                    hint,
                ));
                if let Some(y) = visible_tier_row(inner, row_y, scroll) {
                    hit_map.push_target(
                        Rect::new(inner.x, y, inner.width, 1),
                        HitTarget::FusionRow(idx),
                    );
                }
                if let Some(dd) = setup.tier_dropdown
                    && dd.row == *row
                {
                    let (dropdown_scroll, max_visible) =
                        tier_dropdown_view(setup.configured.len(), dd.selected, dd.scroll);
                    for (offset, (hid, harness)) in setup
                        .configured
                        .iter()
                        .skip(dropdown_scroll)
                        .take(max_visible)
                        .enumerate()
                    {
                        let abs_idx = dropdown_scroll + offset;
                        let is_sel = abs_idx == dd.selected;
                        let is_cur = hid == value;
                        let item_bg = if is_sel { row_focus_bg() } else { surface_bg() };
                        let focus = if is_sel {
                            crate::tui_app::theme::focus_modifier()
                        } else {
                            Modifier::empty()
                        };
                        let marker = if is_sel {
                            "▸ "
                        } else if is_cur {
                            "✓ "
                        } else {
                            "  "
                        };
                        let cmd = format_cmd_line(&harness.command, &harness.args);
                        let mut spans = vec![
                            Span::styled(
                                "                  ",
                                Style::default().bg(item_bg).add_modifier(focus),
                            ),
                            Span::styled(
                                format!("{marker}{hid}"),
                                Style::default()
                                    .fg(if is_sel {
                                        accent_color()
                                    } else if is_cur {
                                        ok_color()
                                    } else {
                                        text_strong_color()
                                    })
                                    .bg(item_bg)
                                    .add_modifier(if is_sel {
                                        Modifier::BOLD | focus
                                    } else {
                                        Modifier::BOLD
                                    }),
                            ),
                            Span::styled(
                                format!("  {cmd} "),
                                text_muted_style().bg(item_bg).add_modifier(focus),
                            ),
                        ];
                        let used: usize = spans.iter().map(|s| s.content.as_ref().width()).sum();
                        let box_w = w.min(64);
                        if used < box_w {
                            spans.push(Span::styled(
                                " ".repeat(box_w - used),
                                Style::default().bg(item_bg).add_modifier(focus),
                            ));
                        }
                        row_y += 1;
                        if let Some(y) = visible_tier_row(inner, row_y, scroll) {
                            hit_map.push_target(
                                Rect::new(
                                    inner.x + 18,
                                    y,
                                    inner.width.saturating_sub(18).min(46),
                                    1,
                                ),
                                HitTarget::TierDropdownOption(abs_idx),
                            );
                        }
                        lines.push(Line::from(spans));
                    }
                }
            }
            TierRow::DelegationPolicy => {
                let flexible = setup.delegation_policy == DelegationPolicy::Flexible;
                let segment_style = |active: bool| {
                    if active && focused {
                        Style::default()
                            .fg(crate::tui_app::theme::on_accent_color())
                            .bg(accent_color())
                            .add_modifier(Modifier::BOLD)
                    } else if active {
                        Style::default()
                            .fg(accent_color())
                            .bg(bg)
                            .add_modifier(Modifier::BOLD)
                    } else {
                        text_muted_style().bg(bg)
                    }
                };
                lines.push(styled_field_row(
                    focused,
                    w,
                    "Delegation",
                    16,
                    vec![
                        Span::styled(" Flexible ", segment_style(flexible)),
                        Span::styled(" │ ", Style::default().fg(text_muted_color()).bg(bg)),
                        Span::styled(" Coordinator ", segment_style(!flexible)),
                    ],
                    if focused { "←→ switch" } else { "" },
                ));
                if focused {
                    let helper = if flexible {
                        "Flexible: lead may edit directly and delegate"
                    } else {
                        "Coordinator: lead orchestrates only"
                    };
                    lines.push(Line::from(Span::styled(
                        format!("                  {helper}"),
                        text_muted_style(),
                    )));
                    row_y += 1;
                }
                if let Some(y) = visible_tier_row(inner, row_y, scroll) {
                    hit_map.push_target(
                        Rect::new(inner.x, y, inner.width, 1),
                        HitTarget::FusionRow(idx),
                    );
                }
            }
            TierRow::SaveDefaults => {
                lines.push(Line::raw(""));
                row_y += 1;
                let applying =
                    matches!(state.pending_op_kind(), Some(PendingOpKind::ApplyingFusion));
                let label = if applying {
                    let spin = SPINNER[(state.tick as usize) % SPINNER.len()];
                    format!("{spin} Saving...")
                } else {
                    "Save".to_owned()
                };
                let btn = button_span(&label, focused, accent_color());
                let bw = btn.content.as_ref().width() as u16;
                if let Some(y) = visible_tier_row(inner, row_y, scroll) {
                    hit_map.push_target(
                        Rect::new(inner.x + 2, y, bw, 1),
                        HitTarget::FusionAction("save"),
                    );
                }
                lines.push(Line::from(vec![Span::raw("  "), btn]));
            }
            TierRow::ApplySession => {
                let applying =
                    matches!(state.pending_op_kind(), Some(PendingOpKind::ApplyingFusion));
                let label = if applying {
                    let spin = SPINNER[(state.tick as usize) % SPINNER.len()];
                    format!("{spin} Applying...")
                } else {
                    "Save & apply to session".to_owned()
                };
                let btn = button_span(&label, focused, tool_color());
                let bw = btn.content.as_ref().width() as u16;
                if let Some(y) = visible_tier_row(inner, row_y, scroll) {
                    hit_map.push_target(
                        Rect::new(inner.x + 2, y, bw, 1),
                        HitTarget::FusionAction("session"),
                    );
                }
                lines.push(Line::from(vec![Span::raw("  "), btn]));
            }
        }
        if !matches!(row, TierRow::Mode) {
            row_y += 1;
        }
    }

    let flagged = setup.consumer_warning_harnesses();
    if !flagged.is_empty() {
        lines.push(Line::raw(""));
        lines.push(Line::from(Span::styled(
            format!(
                "  Note: [{}] marked consumer-subscription; check provider ToS for automated workers.",
                flagged.join(", ")
            ),
            warn_style(),
        )));
    }
    let visible: Vec<Line<'static>> = lines.into_iter().skip(scroll).take(viewport).collect();
    frame.render_widget(Paragraph::new(visible), inner);
}


fn tier_dropdown_view(total: usize, selected: usize, stored_scroll: usize) -> (usize, usize) {
    let max_visible = 6usize.min(total);
    let max_scroll = total.saturating_sub(max_visible);
    let mut scroll = stored_scroll.min(max_scroll);
    if selected < scroll {
        scroll = selected;
    } else if max_visible > 0 && selected >= scroll + max_visible {
        scroll = (selected + 1).saturating_sub(max_visible).min(max_scroll);
    }
    (scroll, max_visible)
}

fn visible_tier_row(inner: Rect, logical_row: usize, scroll: usize) -> Option<u16> {
    if logical_row < scroll || logical_row >= scroll + inner.height as usize {
        return None;
    }
    Some(inner.y + (logical_row - scroll) as u16)
}

fn tier_focus_logical_row(setup: &SetupScreen, rows: &[TierRow]) -> usize {
    let mut logical = 0usize;
    for (idx, row) in rows.iter().enumerate() {
        let is_focused = idx == setup.tier_focused;
        match row {
            TierRow::Mode => {
                if is_focused {
                    return logical;
                }
                logical += 2;
            }
            TierRow::LeadHarness | TierRow::MiddleHarness | TierRow::WorkerHarness => {
                if is_focused && setup.tier_dropdown.is_none() {
                    return logical;
                }
                logical += 1;
                if let Some(dd) = setup.tier_dropdown
                    && dd.row == *row
                {
                    let (dropdown_scroll, max_visible) =
                        tier_dropdown_view(setup.configured.len(), dd.selected, dd.scroll);
                    if dd.selected >= dropdown_scroll && dd.selected < dropdown_scroll + max_visible
                    {
                        return logical + (dd.selected - dropdown_scroll);
                    }
                    logical += max_visible;
                }
            }
            TierRow::DelegationPolicy => {
                if is_focused {
                    return logical;
                }
                logical += 1;
            }
            TierRow::SaveDefaults => {
                logical += 1;
                if is_focused {
                    return logical;
                }
                logical += 1;
            }
            TierRow::ApplySession => {
                if is_focused {
                    return logical;
                }
                logical += 1;
            }
        }
    }
    logical
}

fn tier_total_logical_rows(setup: &SetupScreen, rows: &[TierRow]) -> usize {
    let delegation_helper = rows.get(setup.tier_focused) == Some(&TierRow::DelegationPolicy)
        && setup.tier_dropdown.is_none();
    let mut logical = 0usize;
    for row in rows {
        match row {
            TierRow::Mode => logical += 2,
            TierRow::LeadHarness | TierRow::MiddleHarness | TierRow::WorkerHarness => {
                logical += 1;
                if setup.tier_dropdown.is_some_and(|dd| dd.row == *row) {
                    logical += 6usize.min(setup.configured.len());
                }
            }
            TierRow::DelegationPolicy => logical += 1,
            TierRow::SaveDefaults => logical += 2,
            TierRow::ApplySession => logical += 1,
        }
    }
    if delegation_helper {
        logical += 1;
    }
    if setup.consumer_warning_harnesses().is_empty() {
        logical
    } else {
        logical + 2
    }
}
