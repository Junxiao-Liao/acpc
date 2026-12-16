use acpc_core::TierMode;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Wrap};
use unicode_width::UnicodeWidthStr;

use crate::tui_app::background::PendingOpKind;
use crate::tui_app::overlay_state::{SetupScreen, TierRow, format_cmd_line};
use crate::tui_app::state::TuiState;
use crate::tui_app::theme::{
    ACCENT, OK_COLOR, ROW_FOCUS_BG, SPINNER, SURFACE_RAISED, TEXT_MUTED, TEXT_STRONG, TOOL_COLOR,
    WARN_COLOR,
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
                Style::default().fg(WARN_COLOR),
            ))),
            inner,
        );
        return;
    }

    let w = inner.width as usize;
    let mut lines: Vec<Line<'static>> = Vec::new();
    let mut row_y = inner.y;
    let tier_rows = setup.tier_rows();

    for (idx, row) in tier_rows.iter().enumerate() {
        let focused = idx == setup.tier_focused && setup.tier_dropdown.is_none();
        let bg = if focused { ROW_FOCUS_BG } else { Color::Reset };
        match row {
            TierRow::Mode => {
                let cards = [
                    (TierMode::Solo, "1-tier"),
                    (TierMode::TwoTier, "2-tier (Lead → Worker)"),
                    (TierMode::ThreeTier, "3-tier (Lead → Middle → Worker)"),
                ];
                let mut mode_spans = Vec::new();
                let mut cx = inner.x + 2 + 16;
                for (card_idx, (mode, label)) in cards.iter().enumerate() {
                    let active = setup.tier_mode == *mode;
                    let text = format!(" {label} ");
                    let cw = text.width() as u16;
                    let style = if active {
                        Style::default()
                            .fg(Color::Black)
                            .bg(ACCENT)
                            .add_modifier(Modifier::BOLD)
                    } else {
                        Style::default().fg(TEXT_MUTED).bg(SURFACE_RAISED)
                    };
                    hit_map.push_target(Rect::new(cx, row_y, cw, 1), HitTarget::TierCard(card_idx));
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
                row_y += 1;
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
                    ROW_FOCUS_BG
                } else {
                    Color::Reset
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
                        Style::default().fg(TEXT_STRONG).bg(row_bg),
                    )],
                    hint,
                ));
                hit_map.push_target(
                    Rect::new(inner.x, row_y, inner.width, 1),
                    HitTarget::FusionRow(idx),
                );
                if let Some(dd) = setup.tier_dropdown
                    && dd.row == *row
                {
                    let max_visible = 6usize.min(setup.configured.len());
                    let max_scroll = setup.configured.len().saturating_sub(max_visible);
                    let mut scroll = dd.scroll.min(max_scroll);
                    if dd.selected < scroll {
                        scroll = dd.selected;
                    } else if max_visible > 0 && dd.selected >= scroll + max_visible {
                        scroll = (dd.selected + 1)
                            .saturating_sub(max_visible)
                            .min(max_scroll);
                    }
                    for (offset, (hid, harness)) in setup
                        .configured
                        .iter()
                        .skip(scroll)
                        .take(max_visible)
                        .enumerate()
                    {
                        let abs_idx = scroll + offset;
                        let is_sel = abs_idx == dd.selected;
                        let is_cur = hid == value;
                        let item_bg = if is_sel { ROW_FOCUS_BG } else { SURFACE_RAISED };
                        let marker = if is_sel {
                            "▶ "
                        } else if is_cur {
                            "✓ "
                        } else {
                            "  "
                        };
                        let cmd = format_cmd_line(&harness.command, &harness.args);
                        let mut spans = vec![
                            Span::raw("                  "),
                            Span::styled(
                                format!("{marker}{hid}"),
                                Style::default()
                                    .fg(if is_sel {
                                        ACCENT
                                    } else if is_cur {
                                        OK_COLOR
                                    } else {
                                        TEXT_STRONG
                                    })
                                    .bg(item_bg)
                                    .add_modifier(if is_sel {
                                        Modifier::BOLD
                                    } else {
                                        Modifier::empty()
                                    }),
                            ),
                            Span::styled(
                                format!("  {cmd} "),
                                Style::default().fg(TEXT_MUTED).bg(item_bg),
                            ),
                        ];
                        let used: usize = spans.iter().map(|s| s.content.as_ref().width()).sum();
                        let box_w = w.min(64);
                        if used < box_w {
                            spans.push(Span::styled(
                                " ".repeat(box_w - used),
                                Style::default().bg(item_bg),
                            ));
                        }
                        row_y += 1;
                        hit_map.push_target(
                            Rect::new(
                                inner.x + 18,
                                row_y,
                                inner.width.saturating_sub(18).min(46),
                                1,
                            ),
                            HitTarget::TierDropdownOption(abs_idx),
                        );
                        lines.push(Line::from(spans));
                    }
                }
            }
            TierRow::LayeringPolicy => {
                lines.push(styled_field_row(
                    focused,
                    w,
                    "Layering",
                    16,
                    vec![Span::styled(
                        format!("‹ {} ›", setup.layering_policy.as_str()),
                        Style::default().fg(TEXT_STRONG).bg(bg),
                    )],
                    if focused { "←→ switch" } else { "" },
                ));
                hit_map.push_target(
                    Rect::new(inner.x, row_y, inner.width, 1),
                    HitTarget::FusionRow(idx),
                );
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
                let btn = button_span(&label, focused, ACCENT);
                let bw = btn.content.as_ref().width() as u16;
                hit_map.push_target(
                    Rect::new(inner.x + 2, row_y, bw, 1),
                    HitTarget::FusionAction("save"),
                );
                lines.push(Line::from(vec![Span::raw("  "), btn]));
            }
            TierRow::ApplySession => {
                let applying =
                    matches!(state.pending_op_kind(), Some(PendingOpKind::ApplyingFusion));
                let label = if applying {
                    let spin = SPINNER[(state.tick as usize) % SPINNER.len()];
                    format!("{spin} Applying...")
                } else {
                    "Apply to this session".to_owned()
                };
                let btn = button_span(&label, focused, TOOL_COLOR);
                let bw = btn.content.as_ref().width() as u16;
                hit_map.push_target(
                    Rect::new(inner.x + 2, row_y, bw, 1),
                    HitTarget::FusionAction("session"),
                );
                lines.push(Line::from(vec![Span::raw("  "), btn]));
            }
        }
        row_y += 1;
    }

    let flagged = setup.consumer_warning_harnesses();
    if !flagged.is_empty() {
        lines.push(Line::raw(""));
        lines.push(Line::from(Span::styled(
            format!(
                "  Note: [{}] marked consumer-subscription; check provider ToS for automated workers.",
                flagged.join(", ")
            ),
            Style::default().fg(WARN_COLOR),
        )));
    }
    frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), inner);
}
