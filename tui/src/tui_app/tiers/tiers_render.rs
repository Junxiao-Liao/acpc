use super::tiers_defaults_render::render_defaults_section;
use super::tiers_rows::{RowHit, TiersRows, value_span};
use crate::strings::tiers;
use crate::tui_app::state::TuiState;
use crate::tui_app::theme::{
    accent_color, err_color, ok_color, on_accent_color, spinner_frame, surface_bg, text_color,
    text_faint_color, text_muted_style, tool_color, warn_color,
};
use crate::tui_app::tiers_state::{CandidateSlot, TiersRow, TiersScreen};
use crate::tui_app::ui_chrome::{HitMap, HitTarget, ScrollZone, render_screen_chrome};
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
            t!(tiers::PENDING_CHANGES),
            Style::default()
                .fg(warn_color())
                .add_modifier(Modifier::BOLD),
        ));
    }
    let hints = [
        ("↑↓", t!(tiers::HINT_MOVE), None),
        ("←→", t!(tiers::HINT_CHANGE), None),
        ("Enter", t!(tiers::HINT_PICK_ACTION), None),
        (
            "Esc",
            t!(tiers::HINT_APPLY_CLOSE),
            Some(HitTarget::CloseOverlay),
        ),
    ];
    render_screen_chrome(frame, area, &breadcrumbs, right_spans, &hints, hit_map)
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
    let scroll = rows
        .focused_line
        .saturating_sub(viewport.saturating_sub(1))
        .min(rows.lines.len().saturating_sub(viewport));
    for RowHit { line, target } in rows.hits {
        if line >= scroll && line < scroll + viewport {
            let y = content.y + (line - scroll) as u16;
            hit_map.push_target(Rect::new(content.x, y, content.width, 1), target);
        }
    }
    let visible: Vec<Line<'static>> = rows.lines.into_iter().skip(scroll).take(viewport).collect();
    frame.render_widget(Paragraph::new(visible), content);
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
        let text = format!(" {shown} ");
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
    if focused {
        let explanation = match policy {
            DelegationPolicy::Flexible => t!(tiers::HELPER_FLEXIBLE),
            DelegationPolicy::Coordinator => t!(tiers::HELPER_COORDINATOR),
        };
        rows.push_note(
            explanation.as_ref(),
            Style::default().fg(text_faint_color()),
        );
    }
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
    if focused {
        rows.push_note(
            t!(tiers::HELPER_TIMEOUT).as_ref(),
            Style::default().fg(text_faint_color()),
        );
    }
}

fn inherit_preview(screen: &TiersScreen, slot: CandidateSlot) -> String {
    let harness_id = screen.draft.harness(slot);
    match screen
        .draft
        .defaults
        .get(harness_id)
        .map(|default| default.model.as_str())
    {
        Some(model) if !model.is_empty() => t!(tiers::INHERIT_MODEL, model = model).into_owned(),
        _ => t!(tiers::INHERIT_HARNESS_DEFAULT).into_owned(),
    }
}

fn render_assignments_section(rows: &mut TiersRows<'_>) {
    rows.push_section_header(t!(tiers::SECTION_ASSIGNMENTS).as_ref());
    let screen = rows.screen;
    for tier in screen.draft.active_tiers() {
        render_tier_assignment(rows, CandidateSlot::first(tier));
    }
    let warnings = screen.consumer_warning_harnesses();
    if !warnings.is_empty() {
        rows.push_text(
            format!(
                "  {}",
                t!(tiers::CONSUMER_WARNING, harnesses = warnings.join(", "))
            ),
            Style::default().fg(warn_color()),
        );
    }
}

fn render_tier_assignment(rows: &mut TiersRows<'_>, slot: CandidateSlot) {
    let screen = rows.screen;
    rows.push_text(format!("  {}", slot.tier.label()), text_muted_style());
    rows.push_text_field(
        TiersRow::TierHarness(slot),
        t!(tiers::FIELD_HARNESS).as_ref(),
        screen.draft.harness(slot),
        t!(tiers::NONE_CONFIGURED).into_owned(),
        t!(tiers::HINT_PICK_STEP).as_ref(),
    );
    if let Some(dropdown) = screen.dropdown
        && dropdown.slot == slot
    {
        render_harness_dropdown(rows, slot, dropdown.selected);
    }
    rows.push_model_field(
        TiersRow::TierModel(slot),
        screen.draft.model(slot),
        inherit_preview(screen, slot),
    );
    rows.push_effort_field(
        TiersRow::TierEffort(slot),
        screen.draft.effort(slot),
        !screen.effort_options_for_candidate(slot).is_empty(),
    );
}

fn render_harness_dropdown(rows: &mut TiersRows<'_>, slot: CandidateSlot, selected: usize) {
    let screen = rows.screen;
    let assigned = screen.draft.harness(slot);
    for (index, (name, _)) in screen.configured.iter().enumerate() {
        let marker = if name == assigned { "● " } else { "  " };
        let style = if index == selected {
            Style::default()
                .fg(on_accent_color())
                .bg(accent_color())
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(text_color()).bg(surface_bg())
        };
        rows.push_dropdown_option(index, Span::styled(format!("{marker}{name}"), style));
    }
}
