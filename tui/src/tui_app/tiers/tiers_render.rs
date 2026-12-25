use std::borrow::Cow;

use super::tiers_assignments_render::render_assignments_section;
use super::tiers_defaults_render::render_defaults_section;
use super::tiers_rows::{RowHit, TiersRows, value_span};
use crate::strings::tiers;
use crate::tui_app::state::TuiState;
use crate::tui_app::theme::{
    accent_color, err_color, ok_color, on_accent_color, spinner_frame, surface_bg,
    text_muted_style, tool_color, warn_color,
};
use crate::tui_app::tiers_state::{TiersRow, TiersScreen};
use crate::tui_app::ui_chrome::{
    HitMap, HitTarget, ScrollZone, render_screen_chrome, render_scrollbar,
};
use acpc_core::{DelegationPolicy, TierMode};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use rust_i18n::t;

pub(crate) fn render_tiers_screen(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &TuiState,
    screen: &TiersScreen,
    hit_map: &mut HitMap,
) {
    let body = render_tiers_chrome(frame, area, state, screen, hit_map);
    if body.height < 4 || body.width < 20 {
        return;
    }
    hit_map.push_scroll_zone(body, ScrollZone::Tiers);

    let status_height = u16::from(!screen.status.is_empty());
    let content = Rect::new(body.x, body.y, body.width, body.height - status_height);
    let mut rows = TiersRows::new(screen, body.width.saturating_sub(1) as usize);
    if screen.configured.is_empty() && !screen.loading {
        render_missing_harnesses(&mut rows);
    } else {
        render_topology_section(&mut rows);
        rows.push_blank();
        render_assignments_section(&mut rows);
        rows.push_blank();
        render_defaults_section(&mut rows, state);
    }
    render_scrolled_rows(frame, content, rows, hit_map);
    if !screen.status.is_empty() {
        render_status_line(frame, body, screen);
    }
}

fn render_tiers_chrome(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &TuiState,
    screen: &TiersScreen,
    hit_map: &mut HitMap,
) -> Rect {
    let crumb = t!(tiers::BREADCRUMB);
    let breadcrumbs = ["acpc", crumb.as_ref()];
    let mut right_spans = Vec::new();
    if screen.loading {
        let spin = spinner_frame(state.viewport.tick);
        right_spans.push(Span::styled(
            t!(tiers::LOADING, spin = spin),
            Style::default()
                .fg(tool_color())
                .add_modifier(Modifier::BOLD),
        ));
    } else if screen.dirty() {
        right_spans.push(Span::styled(
            t!(tiers::CHANGED),
            Style::default()
                .fg(accent_color())
                .add_modifier(Modifier::BOLD),
        ));
    }
    let mut hints = vec![("↑↓", t!(tiers::HINT_MOVE), None)];
    if screen.focused.has_steps() {
        hints.push(("←→", t!(tiers::HINT_CHANGE), None));
    }
    hints.extend([
        ("Enter", enter_hint(screen), None),
        (
            "Esc",
            t!(tiers::HINT_APPLY_CLOSE),
            Some(HitTarget::CloseOverlay),
        ),
    ]);
    render_screen_chrome(frame, area, &breadcrumbs, right_spans, &hints, hit_map)
}

fn enter_hint(screen: &TiersScreen) -> Cow<'static, str> {
    match screen.focused {
        _ if screen.dropdown.is_some() => t!(tiers::HINT_PICK_ACTION),
        TiersRow::TierHarness(_) | TiersRow::TierModel(_) | TiersRow::DefaultModel(_) => {
            t!(tiers::HINT_PICK_ACTION)
        }
        row @ (TiersRow::Candidate(_) | TiersRow::HarnessDefaults(_)) => {
            if screen.opened == Some(row) {
                t!(tiers::HINT_FOLD)
            } else {
                t!(tiers::HINT_EDIT)
            }
        }
        TiersRow::AddCandidate(_) => t!(tiers::HINT_ADD),
        TiersRow::RemoveCandidate(_) => t!(tiers::HINT_REMOVE),
        TiersRow::ProbeModels(_) => t!(tiers::HINT_LOAD),
        _ => t!(tiers::HINT_NEXT),
    }
}

fn render_missing_harnesses(rows: &mut TiersRows<'_>) {
    rows.push_blank();
    rows.push_text(
        t!(tiers::NO_HARNESSES).into_owned(),
        Style::default().fg(warn_color()),
    );
    rows.push_text(
        t!(tiers::OPEN_CONNECT_FIRST).into_owned(),
        text_muted_style(),
    );
}

fn render_scrolled_rows(
    frame: &mut Frame<'_>,
    content: Rect,
    rows: TiersRows<'_>,
    hit_map: &mut HitMap,
) {
    let viewport = content.height as usize;
    let total = rows.lines.len();
    let scroll = rows
        .focused_line
        .saturating_sub(viewport / 2)
        .min(rows.lines.len().saturating_sub(viewport));
    for RowHit { line, target } in rows.hits {
        if line >= scroll && line < scroll + viewport {
            let y = content.y + (line - scroll) as u16;
            hit_map.push_target(Rect::new(content.x, y, content.width, 1), target);
        }
    }
    let visible: Vec<Line<'static>> = rows.lines.into_iter().skip(scroll).take(viewport).collect();
    frame.render_widget(Paragraph::new(visible), content);
    render_scrollbar(frame, content, total, viewport, scroll, false);
}

fn render_status_line(frame: &mut Frame<'_>, body: Rect, screen: &TiersScreen) {
    let color = if screen.status_is_error {
        err_color()
    } else {
        ok_color()
    };
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            format!("  {}", screen.status),
            Style::default().fg(color),
        ))),
        Rect::new(body.x, body.y + body.height - 1, body.width, 1),
    );
}

fn stepped_value_spans<T: Copy + PartialEq, L: AsRef<str>>(
    options: &[(T, L)],
    current: T,
    focused: bool,
    width: usize,
) -> Vec<Span<'static>> {
    let mut spans = Vec::new();
    for (index, (value, label)) in options.iter().enumerate() {
        if index > 0 {
            spans.push(Span::styled("  ", Style::default().bg(surface_bg())));
        }
        let active = current == *value;
        let label = label.as_ref();
        let shown = if width < 92 {
            label.split('(').next().unwrap_or(label).trim()
        } else {
            label
        };
        let text = if active {
            format!("‹{shown}›")
        } else {
            format!(" {shown} ")
        };
        let style = if active && focused {
            Style::default()
                .fg(on_accent_color())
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
        spans.push(Span::styled(text, style));
    }
    spans
}

fn render_topology_section(rows: &mut TiersRows<'_>) {
    rows.push_section_header(t!(tiers::SECTION_TOPOLOGY).as_ref());
    render_mode_row(rows);
    if rows.screen.draft.tier_mode != TierMode::Solo {
        render_delegation_row(rows);
        render_delegation_timeout_row(rows);
    }
}

fn render_mode_row(rows: &mut TiersRows<'_>) {
    let modes = [
        (TierMode::Solo, t!(tiers::MODE_SOLO)),
        (TierMode::TwoTier, t!(tiers::MODE_TWO_TIER)),
        (TierMode::ThreeTier, t!(tiers::MODE_THREE_TIER)),
    ];
    let value_spans = stepped_value_spans(
        &modes,
        rows.screen.draft.tier_mode,
        rows.is_focused(TiersRow::Mode),
        rows.width,
    );
    rows.push_field(
        TiersRow::Mode,
        t!(tiers::FIELD_MODE).as_ref(),
        value_spans,
        t!(tiers::HINT_STEP).as_ref(),
    );
}

fn render_delegation_row(rows: &mut TiersRows<'_>) {
    let policy = rows.screen.draft.delegation_policy;
    let focused = rows.is_focused(TiersRow::Delegation);
    let policies = [
        (DelegationPolicy::Flexible, t!(tiers::POLICY_FLEXIBLE)),
        (DelegationPolicy::Coordinator, t!(tiers::POLICY_COORDINATOR)),
    ];
    let value_spans = stepped_value_spans(&policies, policy, focused, rows.width);
    rows.push_field(
        TiersRow::Delegation,
        t!(tiers::FIELD_DELEGATION).as_ref(),
        value_spans,
        t!(tiers::HINT_STEP).as_ref(),
    );
    let explanation = match policy {
        DelegationPolicy::Flexible => t!(tiers::HELPER_FLEXIBLE),
        DelegationPolicy::Coordinator => t!(tiers::HELPER_COORDINATOR),
    };
    rows.push_note(explanation.as_ref());
}

fn render_delegation_timeout_row(rows: &mut TiersRows<'_>) {
    let focused = rows.is_focused(TiersRow::DelegationTimeout);
    let display = t!(
        tiers::TIMEOUT_VALUE,
        seconds = rows.screen.draft.delegation_timeout_secs
    );
    rows.push_field(
        TiersRow::DelegationTimeout,
        t!(tiers::FIELD_TIMEOUT).as_ref(),
        vec![value_span(display.as_ref(), focused, true)],
        t!(tiers::HINT_STEP).as_ref(),
    );
    rows.push_note(t!(tiers::HELPER_TIMEOUT).as_ref());
}
