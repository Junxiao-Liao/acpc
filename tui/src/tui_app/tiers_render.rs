use acpc_core::{DelegationPolicy, TierMode};
use acpc_protocol::orchestration::Tier;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use rust_i18n::t;
use unicode_width::UnicodeWidthStr;

use crate::strings::{app, tiers};
use crate::tui_app::background::PendingOpKind;
use crate::tui_app::state::TuiState;
use crate::tui_app::theme::{
    SPINNER, accent_color, err_color, ok_color, on_accent_color, surface_bg, text_color,
    text_faint_color, text_muted_style, text_strong_style, tool_color, warn_color,
};
use crate::tui_app::tiers_state::{TiersRow, TiersScreen};
use crate::tui_app::ui_chrome::{
    HitMap, HitTarget, ScrollZone, button_span, render_screen_chrome, styled_field_row,
};

const LABEL_W: usize = 14;

struct RowHit {
    line: usize,
    x: u16,
    width: u16,
    target: HitTarget,
}

pub fn render_tiers_screen(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &TuiState,
    screen: &TiersScreen,
    hit_map: &mut HitMap,
) {
    let has_live = state.session_connected;
    let crumb = t!(tiers::BREADCRUMB);
    let breadcrumbs = ["acpc", crumb.as_ref()];
    let mut right_spans = Vec::new();
    if screen.loading {
        let spin = SPINNER[(state.tick as usize) % SPINNER.len()];
        right_spans.push(Span::styled(
            t!(tiers::LOADING, spin = spin),
            Style::default()
                .fg(tool_color())
                .add_modifier(Modifier::BOLD),
        ));
    } else if screen.dirty() {
        right_spans.push(Span::styled(
            t!(tiers::UNSAVED_CHANGES),
            Style::default()
                .fg(warn_color())
                .add_modifier(Modifier::BOLD),
        ));
    }
    right_spans.push(Span::styled(
        format!("{} ", screen.draft.tier_mode.label()),
        text_muted_style(),
    ));

    let hints: Vec<(&str, std::borrow::Cow<'static, str>, Option<HitTarget>)> = vec![
        ("Tab", t!(app::HINT_SECTIONS), None),
        ("↑↓", t!(app::HINT_MOVE), None),
        ("←→", t!(app::HINT_VALUE), None),
        ("Enter", t!(app::HINT_SELECT), None),
        ("Esc", t!(app::HINT_CLOSE), Some(HitTarget::CloseOverlay)),
    ];
    let body = render_screen_chrome(frame, area, &breadcrumbs, right_spans, &hints, hit_map);
    if body.height < 4 || body.width < 20 {
        return;
    }
    hit_map.push_scroll_zone(body, ScrollZone::Tiers);

    let status_lines = usize::from(!screen.status.is_empty());
    let content_height = body.height as usize - status_lines;
    let content = Rect::new(body.x, body.y, body.width, content_height as u16);

    let width = body.width.saturating_sub(1) as usize;
    let mut lines: Vec<Line<'static>> = Vec::new();
    let mut hits: Vec<RowHit> = Vec::new();
    let mut focused_line = 0usize;

    if screen.configured.is_empty() && !screen.loading {
        lines.push(Line::raw(""));
        lines.push(Line::from(Span::styled(
            t!(tiers::NO_HARNESSES),
            Style::default().fg(warn_color()),
        )));
        lines.push(Line::from(Span::styled(
            t!(tiers::OPEN_CONNECT_FIRST),
            text_muted_style(),
        )));
    } else {
        render_topology_section(
            screen,
            has_live,
            width,
            &mut lines,
            &mut hits,
            &mut focused_line,
        );
        lines.push(Line::raw(""));
        render_assignments_section(
            screen,
            has_live,
            width,
            &mut lines,
            &mut hits,
            &mut focused_line,
        );
        lines.push(Line::raw(""));
        render_defaults_section(
            state,
            screen,
            has_live,
            width,
            &mut lines,
            &mut hits,
            &mut focused_line,
        );
        lines.push(Line::raw(""));
        render_actions_section(screen, has_live, &mut lines, &mut hits, &mut focused_line);
    }

    let viewport = content.height as usize;
    let total = lines.len();
    let max_scroll = total.saturating_sub(viewport);
    let scroll = focused_line
        .saturating_sub(viewport.saturating_sub(1))
        .min(max_scroll);

    for hit in &hits {
        if hit.line < scroll || hit.line >= scroll + viewport {
            continue;
        }
        let y = content.y + (hit.line - scroll) as u16;
        let x = content.x + hit.x;
        let w = if hit.width == 0 {
            content.width.saturating_sub(hit.x)
        } else {
            hit.width
        };
        hit_map.push_target(Rect::new(x, y, w, 1), hit.target.clone());
    }

    let visible: Vec<Line<'static>> = lines.into_iter().skip(scroll).take(viewport).collect();
    frame.render_widget(Paragraph::new(visible), content);

    if !screen.status.is_empty() {
        let color = if screen.status_is_error {
            err_color()
        } else {
            ok_color()
        };
        let y = body.y + body.height - 1;
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                format!("  {}", screen.status),
                Style::default().fg(color),
            ))),
            Rect::new(body.x, y, body.width, 1),
        );
    }
}

fn row_focused(screen: &TiersScreen, row: TiersRow, has_live: bool) -> bool {
    if screen.dropdown.is_some() {
        return false;
    }
    screen.focused_row(has_live) == Some(row)
}

fn note_focus(
    screen: &TiersScreen,
    row: TiersRow,
    has_live: bool,
    lines: &[Line<'static>],
    focused_line: &mut usize,
) {
    if row_focused(screen, row, has_live) {
        *focused_line = lines.len().saturating_sub(1);
    }
}

fn push_line_hit(hits: &mut Vec<RowHit>, lines: &[Line<'static>], target: HitTarget) {
    hits.push(RowHit {
        line: lines.len() - 1,
        x: 0,
        width: 0,
        target,
    });
}

fn section_header(lines: &mut Vec<Line<'static>>, title: &str) {
    lines.push(Line::from(Span::styled(
        format!("  {title}"),
        text_strong_style().add_modifier(Modifier::BOLD),
    )));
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

fn render_topology_section(
    screen: &TiersScreen,
    has_live: bool,
    width: usize,
    lines: &mut Vec<Line<'static>>,
    hits: &mut Vec<RowHit>,
    focused_line: &mut usize,
) {
    section_header(lines, t!(tiers::SECTION_TOPOLOGY).as_ref());

    let focused = row_focused(screen, TiersRow::Mode, has_live);
    let modes = [
        (TierMode::Solo, t!(tiers::MODE_SOLO)),
        (TierMode::TwoTier, t!(tiers::MODE_TWO_TIER)),
        (TierMode::ThreeTier, t!(tiers::MODE_THREE_TIER)),
    ];
    let value_spans = stepped_value_spans(&modes, screen.draft.tier_mode, focused, width);
    let step_hint = t!(tiers::HINT_STEP);
    lines.push(styled_field_row(
        focused,
        width,
        t!(tiers::FIELD_MODE).as_ref(),
        LABEL_W,
        value_spans,
        if focused { step_hint.as_ref() } else { "" },
    ));
    note_focus(screen, TiersRow::Mode, has_live, lines, focused_line);
    push_line_hit(hits, lines, HitTarget::TiersRow(TiersRow::Mode));

    if screen.draft.tier_mode != TierMode::Solo {
        let focused = row_focused(screen, TiersRow::Delegation, has_live);
        let policies = [
            (DelegationPolicy::Flexible, t!(tiers::POLICY_FLEXIBLE)),
            (DelegationPolicy::Coordinator, t!(tiers::POLICY_COORDINATOR)),
        ];
        let value_spans =
            stepped_value_spans(&policies, screen.draft.delegation_policy, focused, width);
        let step_hint = t!(tiers::HINT_STEP);
        lines.push(styled_field_row(
            focused,
            width,
            t!(tiers::FIELD_DELEGATION).as_ref(),
            LABEL_W,
            value_spans,
            if focused { step_hint.as_ref() } else { "" },
        ));
        note_focus(screen, TiersRow::Delegation, has_live, lines, focused_line);
        push_line_hit(hits, lines, HitTarget::TiersRow(TiersRow::Delegation));
        let helper = match screen.draft.delegation_policy {
            DelegationPolicy::Flexible => t!(tiers::HELPER_FLEXIBLE),
            DelegationPolicy::Coordinator => t!(tiers::HELPER_COORDINATOR),
        };
        lines.push(Line::from(Span::styled(
            format!("      {helper}"),
            Style::default().fg(text_faint_color()),
        )));

        let timeout_row = TiersRow::DelegationTimeout;
        let focused = row_focused(screen, timeout_row, has_live);
        let display = t!(
            tiers::TIMEOUT_VALUE,
            seconds = screen.draft.delegation_timeout_secs
        )
        .into_owned();
        let step_hint = t!(tiers::HINT_STEP);
        lines.push(styled_field_row(
            focused,
            width,
            t!(tiers::FIELD_TIMEOUT).as_ref(),
            LABEL_W,
            vec![value_span(&display, focused, true)],
            if focused { step_hint.as_ref() } else { "" },
        ));
        note_focus(screen, timeout_row, has_live, lines, focused_line);
        push_line_hit(hits, lines, HitTarget::TiersRow(timeout_row));
        lines.push(Line::from(Span::styled(
            format!("      {}", t!(tiers::HELPER_TIMEOUT)),
            Style::default().fg(text_faint_color()),
        )));
    }
}

fn inherit_preview(screen: &TiersScreen, tier: Tier) -> String {
    let harness_id = screen.draft.harness(tier);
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

fn render_assignments_section(
    screen: &TiersScreen,
    has_live: bool,
    width: usize,
    lines: &mut Vec<Line<'static>>,
    hits: &mut Vec<RowHit>,
    focused_line: &mut usize,
) {
    section_header(lines, t!(tiers::SECTION_ASSIGNMENTS).as_ref());
    let names: Vec<String> = screen.configured.iter().map(|(id, _)| id.clone()).collect();

    for tier in screen.draft.active_tiers() {
        lines.push(Line::from(Span::styled(
            format!("    {}", tier.label()),
            Style::default()
                .fg(tool_color())
                .add_modifier(Modifier::BOLD),
        )));

        let harness_row = TiersRow::TierHarness(tier);
        let focused = row_focused(screen, harness_row, has_live);
        let harness_id = screen.draft.harness(tier).to_owned();
        let display = if harness_id.is_empty() {
            t!(tiers::NONE_CONFIGURED).into_owned()
        } else {
            harness_id.clone()
        };
        let pick_step_hint = t!(tiers::HINT_PICK_STEP);
        lines.push(styled_field_row(
            focused,
            width,
            t!(tiers::FIELD_HARNESS).as_ref(),
            LABEL_W,
            vec![value_span(&display, focused, !harness_id.is_empty())],
            if focused { pick_step_hint.as_ref() } else { "" },
        ));
        note_focus(screen, harness_row, has_live, lines, focused_line);
        push_line_hit(hits, lines, HitTarget::TiersRow(harness_row));

        if let Some(dropdown) = screen.dropdown
            && dropdown.tier == tier
        {
            for (index, name) in names.iter().enumerate() {
                let selected = index == dropdown.selected;
                let marker = if name == &harness_id { "● " } else { "  " };
                let style = if selected {
                    Style::default()
                        .fg(on_accent_color())
                        .bg(accent_color())
                        .add_modifier(Modifier::BOLD)
                } else {
                    Style::default().fg(text_color()).bg(surface_bg())
                };
                lines.push(Line::from(vec![
                    Span::styled("      ", Style::default().bg(surface_bg())),
                    Span::styled(format!("{marker}{name}"), style),
                ]));
                push_line_hit(hits, lines, HitTarget::TiersDropdownOption(index));
            }
        }

        let model_row = TiersRow::TierModel(tier);
        let focused = row_focused(screen, model_row, has_live);
        let model = screen.draft.model(tier);
        let inherited = model.is_empty();
        let display = if inherited {
            inherit_preview(screen, tier)
        } else {
            model.to_owned()
        };
        let pick_hint = t!(tiers::HINT_PICK);
        lines.push(styled_field_row(
            focused,
            width,
            t!(tiers::FIELD_MODEL).as_ref(),
            LABEL_W,
            vec![value_span(&display, focused, !inherited)],
            if focused { pick_hint.as_ref() } else { "" },
        ));
        note_focus(screen, model_row, has_live, lines, focused_line);
        push_line_hit(hits, lines, HitTarget::TiersRow(model_row));

        let effort_row = TiersRow::TierEffort(tier);
        let focused = row_focused(screen, effort_row, has_live);
        let effort = screen.draft.effort(tier);
        let display = if !steppable_effort(inherited) || effort.is_empty() {
            t!(tiers::INHERIT).into_owned()
        } else {
            effort.to_owned()
        };
        let step_hint = t!(tiers::HINT_STEP);
        let needs_model_hint = t!(tiers::HINT_NEEDS_MODEL);
        let hint = if focused && steppable_effort(inherited) {
            step_hint.as_ref()
        } else if focused {
            needs_model_hint.as_ref()
        } else {
            ""
        };
        lines.push(styled_field_row(
            focused,
            width,
            t!(tiers::FIELD_EFFORT).as_ref(),
            LABEL_W,
            vec![value_span(
                &display,
                focused,
                !effort.is_empty() && steppable_effort(inherited),
            )],
            hint,
        ));
        note_focus(screen, effort_row, has_live, lines, focused_line);
        push_line_hit(hits, lines, HitTarget::TiersRow(effort_row));
    }

    let warnings = screen.consumer_warning_harnesses();
    if !warnings.is_empty() {
        lines.push(Line::from(Span::styled(
            t!(tiers::CONSUMER_WARNING, harnesses = warnings.join(", ")),
            Style::default().fg(warn_color()),
        )));
    }
}

fn steppable_effort(inherited_model: bool) -> bool {
    !inherited_model
}

fn render_defaults_section(
    state: &TuiState,
    screen: &TiersScreen,
    has_live: bool,
    width: usize,
    lines: &mut Vec<Line<'static>>,
    hits: &mut Vec<RowHit>,
    focused_line: &mut usize,
) {
    section_header(lines, t!(tiers::SECTION_DEFAULTS).as_ref());
    for (index, (id, _)) in screen.configured.iter().enumerate() {
        let stale = screen.catalog_stale(id);
        let probing = matches!(
            state.pending_op_kind(),
            Some(PendingOpKind::ProbingHarness(probing_id)) if probing_id == id
        );
        let mut header = format!("    {id}");
        if probing {
            let spin = SPINNER[(state.tick as usize) % SPINNER.len()];
            header.push_str(t!(tiers::PROBING_SUFFIX, spin = spin).as_ref());
        } else if stale {
            header.push_str(t!(tiers::NO_MODELS_CACHED).as_ref());
        }
        lines.push(Line::from(Span::styled(
            header,
            Style::default()
                .fg(tool_color())
                .add_modifier(Modifier::BOLD),
        )));

        let draft_default = screen.draft.defaults.get(id).cloned().unwrap_or(
            crate::tui_app::tiers_state::HarnessDefaultDraft {
                model: String::new(),
                effort: String::new(),
            },
        );

        let model_row = TiersRow::DefaultModel(index);
        let focused = row_focused(screen, model_row, has_live);
        let display = if draft_default.model.is_empty() {
            t!(tiers::AGENT_DEFAULT).into_owned()
        } else {
            draft_default.model.clone()
        };
        let pick_hint = t!(tiers::HINT_PICK);
        lines.push(styled_field_row(
            focused,
            width,
            t!(tiers::FIELD_MODEL).as_ref(),
            LABEL_W,
            vec![value_span(
                &display,
                focused,
                !draft_default.model.is_empty(),
            )],
            if focused { pick_hint.as_ref() } else { "" },
        ));
        note_focus(screen, model_row, has_live, lines, focused_line);
        push_line_hit(hits, lines, HitTarget::TiersRow(model_row));

        let effort_row = TiersRow::DefaultEffort(index);
        let focused = row_focused(screen, effort_row, has_live);
        let display = if draft_default.effort.is_empty() {
            t!(tiers::AGENT_DEFAULT).into_owned()
        } else {
            draft_default.effort.clone()
        };
        let step_hint = t!(tiers::HINT_STEP);
        lines.push(styled_field_row(
            focused,
            width,
            t!(tiers::FIELD_EFFORT).as_ref(),
            LABEL_W,
            vec![value_span(
                &display,
                focused,
                !draft_default.effort.is_empty(),
            )],
            if focused { step_hint.as_ref() } else { "" },
        ));
        note_focus(screen, effort_row, has_live, lines, focused_line);
        push_line_hit(hits, lines, HitTarget::TiersRow(effort_row));

        if stale {
            let probe_row = TiersRow::ProbeModels(index);
            let focused = row_focused(screen, probe_row, has_live);
            lines.push(Line::from(vec![
                Span::styled("      ", Style::default().bg(surface_bg())),
                button_span(t!(tiers::PROBE_MODELS).as_ref(), focused, accent_color()),
            ]));
            note_focus(screen, probe_row, has_live, lines, focused_line);
            push_line_hit(hits, lines, HitTarget::TiersRow(probe_row));
        }
    }
}

fn render_actions_section(
    screen: &TiersScreen,
    has_live: bool,
    lines: &mut Vec<Line<'static>>,
    hits: &mut Vec<RowHit>,
    focused_line: &mut usize,
) {
    section_header(lines, t!(app::SAVE).as_ref());
    let save_focused = row_focused(screen, TiersRow::Save, has_live);
    let apply_focused = row_focused(screen, TiersRow::SaveApply, has_live);
    let save_button = button_span(t!(app::SAVE).as_ref(), save_focused, accent_color());
    let save_width = save_button.content.as_ref().width() as u16;
    let mut spans = vec![
        Span::styled("      ", Style::default().bg(surface_bg())),
        save_button,
    ];
    let mut apply_x = 0u16;
    let mut apply_width = 0u16;
    if has_live {
        let apply_button = button_span(
            t!(tiers::SAVE_APPLY).as_ref(),
            apply_focused,
            accent_color(),
        );
        apply_width = apply_button.content.as_ref().width() as u16;
        apply_x = 6 + save_width + 2;
        spans.push(Span::styled("  ", Style::default().bg(surface_bg())));
        spans.push(apply_button);
    }
    lines.push(Line::from(spans));
    let line = lines.len() - 1;
    if save_focused {
        *focused_line = line;
    }
    if apply_focused {
        *focused_line = line;
    }
    hits.push(RowHit {
        line,
        x: 6,
        width: save_width,
        target: HitTarget::TiersRow(TiersRow::Save),
    });
    if has_live {
        hits.push(RowHit {
            line,
            x: apply_x,
            width: apply_width,
            target: HitTarget::TiersRow(TiersRow::SaveApply),
        });
    }
}

fn value_span(text: &str, focused: bool, set: bool) -> Span<'static> {
    if focused {
        Span::styled(
            format!(" {text} "),
            Style::default()
                .fg(on_accent_color())
                .bg(accent_color())
                .add_modifier(Modifier::BOLD),
        )
    } else if set {
        Span::styled(
            format!(" {text} "),
            Style::default()
                .fg(text_color())
                .bg(surface_bg())
                .add_modifier(Modifier::BOLD),
        )
    } else {
        Span::styled(format!(" {text} "), text_muted_style().bg(surface_bg()))
    }
}
