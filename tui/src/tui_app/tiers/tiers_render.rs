use std::borrow::Cow;

use super::tiers_assignments_render::render_assignments_section;
use super::tiers_defaults_render::render_defaults_section;
use super::tiers_rows::{FieldValue, RowHit, TiersRows, ValuePart};
use crate::strings::{app, tiers};
use crate::tui_app::markdown::wrap_words;
use crate::tui_app::state::TuiState;
use crate::tui_app::theme::{
    accent_color, err_color, filled_style, ok_color, spinner_frame, surface_bg, text_muted_style,
    tool_color,
};
use crate::tui_app::tiers_state::{TiersRow, TiersScreen};
use crate::tui_app::ui_chrome::{
    HitMap, HitTarget, ScrollZone, render_screen_chrome, render_scrollbar,
};
use acpc_core::{DelegationPolicy, TierMode};
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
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

    let status = status_lines(screen, body.width);
    let status_height = (status.len() as u16).min(body.height / 2);
    let [content, status_area] =
        Layout::vertical([Constraint::Fill(1), Constraint::Length(status_height)]).areas(body);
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
    frame.render_widget(Paragraph::new(status), status_area);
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
    let picks_harness = screen.dropdown.is_some();
    let mut hints = vec![("↑↓", t!(app::HINT_MOVE), None)];
    if screen.focus_has_steps() && !picks_harness {
        hints.push(("←→", t!(app::HINT_CHANGE), None));
    }
    hints.extend(enter_hint(screen).map(|hint| ("Enter", hint, None)));
    let leave = if screen.edits_note() {
        t!(app::HINT_CANCEL)
    } else if picks_harness || !screen.dirty() {
        t!(app::HINT_CLOSE)
    } else if !screen.has_edits_to_apply() {
        t!(app::HINT_DISCARD)
    } else {
        t!(tiers::HINT_APPLY_CLOSE)
    };
    hints.push(("Esc", leave, Some(HitTarget::CloseOverlay)));
    render_screen_chrome(frame, area, &breadcrumbs, right_spans, &hints, hit_map)
}

fn enter_hint(screen: &TiersScreen) -> Option<Cow<'static, str>> {
    let hint = match screen.focused {
        _ if screen.dropdown.is_some() => app::HINT_SELECT,
        TiersRow::TierHarness(_) | TiersRow::TierModel(_) | TiersRow::DefaultModel(_) => {
            app::HINT_SELECT
        }
        row @ (TiersRow::Candidate(_) | TiersRow::HarnessDefaults(_)) => {
            if screen.opened == Some(row) {
                tiers::HINT_FOLD
            } else {
                app::HINT_EDIT
            }
        }
        TiersRow::Note(_) if screen.edits_note() => tiers::HINT_DONE,
        TiersRow::Note(_) => app::HINT_EDIT,
        TiersRow::AddCandidate(_) => app::HINT_ADD,
        TiersRow::RemoveCandidate(_) => tiers::HINT_REMOVE,
        TiersRow::ProbeModels(_) => app::HINT_LOAD,
        _ => return None,
    };
    Some(t!(hint))
}

fn render_missing_harnesses(rows: &mut TiersRows<'_>) {
    rows.push_blank();
    rows.push_text(
        format!("  {}", t!(app::PLACEHOLDER_CONNECT)),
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
    for RowHit {
        line,
        columns,
        target,
    } in rows.hits
    {
        if line >= scroll && line < scroll + viewport {
            let columns = columns.unwrap_or(0..content.width as usize);
            let row = Rect::new(
                content.x + columns.start as u16,
                content.y + (line - scroll) as u16,
                columns.len() as u16,
                1,
            );
            hit_map.push_target(row.intersection(content), target);
        }
    }
    let visible: Vec<Line<'static>> = rows.lines.into_iter().skip(scroll).take(viewport).collect();
    frame.render_widget(Paragraph::new(visible), content);
    render_scrollbar(frame, content, total, viewport, scroll, false);
}

fn status_lines(screen: &TiersScreen, width: u16) -> Vec<Line<'static>> {
    if screen.status.is_empty() {
        return Vec::new();
    }
    let color = if screen.status_is_error {
        err_color()
    } else {
        ok_color()
    };
    wrap_words(&screen.status, width.saturating_sub(4) as usize)
        .into_iter()
        .map(|row| {
            Line::from(Span::styled(
                format!("  {}", row.text),
                Style::default().fg(color),
            ))
        })
        .collect()
}

fn choice_parts<T: Copy + PartialEq, L: AsRef<str>>(
    options: &[(T, L)],
    current: T,
    focused: bool,
    width: usize,
) -> Vec<ValuePart> {
    let chosen = options
        .iter()
        .position(|(value, _)| *value == current)
        .unwrap_or_default();
    options
        .iter()
        .enumerate()
        .flat_map(|(index, (_, label))| {
            let gap = if index > 0 { "  " } else { "" };
            [
                Span::raw(gap).into(),
                choice_part(
                    label.as_ref(),
                    index as isize - chosen as isize,
                    focused,
                    width,
                ),
            ]
        })
        .collect()
}

fn choice_part(label: &str, distance: isize, focused: bool, width: usize) -> ValuePart {
    let shown = if width < 92 {
        label.split('(').next().unwrap_or(label).trim()
    } else {
        label
    };
    let chosen = distance == 0;
    let text = if chosen {
        format!("‹{shown}›")
    } else {
        format!(" {shown} ")
    };
    let style = if chosen && focused {
        filled_style(accent_color())
    } else if chosen {
        Style::default()
            .fg(accent_color())
            .bg(surface_bg())
            .add_modifier(Modifier::BOLD)
    } else {
        text_muted_style().bg(surface_bg())
    };
    ValuePart::stepping(Span::styled(text, style), distance)
}

fn render_topology_section(rows: &mut TiersRows<'_>) {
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
    let value = choice_parts(
        &modes,
        rows.screen.draft.tier_mode,
        rows.is_focused(TiersRow::Mode),
        rows.width,
    );
    rows.push_field(TiersRow::Mode, t!(tiers::FIELD_MODE).as_ref(), value);
}

fn render_delegation_row(rows: &mut TiersRows<'_>) {
    let policy = rows.screen.draft.delegation_policy;
    let focused = rows.is_focused(TiersRow::Delegation);
    let policies = [
        (DelegationPolicy::Flexible, t!(tiers::POLICY_FLEXIBLE)),
        (DelegationPolicy::Coordinator, t!(tiers::POLICY_COORDINATOR)),
    ];
    let value = choice_parts(&policies, policy, focused, rows.width);
    rows.push_field(
        TiersRow::Delegation,
        t!(tiers::FIELD_DELEGATION).as_ref(),
        value,
    );
}

fn render_delegation_timeout_row(rows: &mut TiersRows<'_>) {
    let value = match rows.screen.draft.delegation_timeout_secs {
        0 => t!(tiers::NO_LIMIT),
        seconds => t!(tiers::TIMEOUT_VALUE, seconds = seconds),
    };
    rows.push_text_field(
        TiersRow::DelegationTimeout,
        t!(tiers::FIELD_TIMEOUT).as_ref(),
        &FieldValue::Set(value.into_owned()),
    );
}
