use acpc_core::TierMode;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use unicode_width::UnicodeWidthStr;

use crate::tui_app::background::PendingOpKind;
use crate::tui_app::overlay_state::SetupScreen;
use crate::tui_app::state::TuiState;
use crate::tui_app::theme::{
    SPINNER, accent_style, text_color, text_muted_color, tool_color, user_color, warn_style,
};
use crate::tui_app::ui_chrome::{
    HitMap, HitTarget, ScrollZone, full_row, panel_block, render_scrollbar,
};

type ModelLineIndex = (usize, usize, Option<(u16, u16)>);

pub fn render_models_step(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &TuiState,
    setup: &SetupScreen,
    hit_map: &mut HitMap,
) {
    let block = panel_block("Models", true);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.height < 3 || inner.width < 20 {
        return;
    }
    hit_map.push_scroll_zone(inner, ScrollZone::SetupModels);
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

    let w = inner.width.saturating_sub(1) as usize;
    let mut lines: Vec<Line<'static>> = Vec::new();
    let mut model_line_indexes: Vec<ModelLineIndex> = Vec::new();
    let mut idx = 0usize;

    lines.push(Line::from(Span::styled(
        "  Harness defaults (Enter pick · p probe · Backspace clear)",
        accent_style().add_modifier(Modifier::BOLD),
    )));

    for (id, harness) in &setup.configured {
        let selected = idx == setup.model_selected;
        let model = harness.default_model().unwrap_or("(agent default)");
        let cached = setup.harness_models.get(id).map(Vec::len).unwrap_or(0);
        let probing = matches!(
            state.pending_op_kind(),
            Some(PendingOpKind::ProbingHarness(probing_id)) if probing_id == id
        );
        let right = if probing {
            let spin = SPINNER[(state.tick as usize) % SPINNER.len()];
            format!("{model}  ·  {spin} probing...")
        } else {
            format!("{model}  ·  {cached} cached model(s)  [p probe]")
        };
        let left = format!("Harness: {id}");
        lines.push(full_row(
            selected,
            w,
            &left,
            &right,
            crate::tui_app::theme::text_color(),
            if harness.default_model.is_some() {
                user_color()
            } else {
                text_muted_color()
            },
        ));
        let line_index = lines.len() - 1;
        let badge = "[p probe]";
        let badge_x = if !probing && right.ends_with(badge) {
            let right_x = 2 + left.width() + 2;
            let x = right_x + right.width().saturating_sub(badge.width());
            (x + badge.width() <= w).then_some((x as u16, badge.width() as u16))
        } else {
            None
        };
        model_line_indexes.push((idx, line_index, badge_x));
        idx += 1;
    }

    lines.push(Line::raw(""));
    lines.push(Line::from(Span::styled(
        format!(
            "  {} tier overrides (inherits harness default when blank)",
            setup.tier_mode.label()
        ),
        Style::default()
            .fg(tool_color())
            .add_modifier(Modifier::BOLD),
    )));

    let mut tier_slots: Vec<(&str, &str, &str)> =
        vec![("Lead tier", &setup.lead_harness, &setup.lead_model)];
    if setup.tier_mode == TierMode::ThreeTier {
        tier_slots.push(("Middle tier", &setup.middle_harness, &setup.middle_model));
    }
    if setup.tier_mode != TierMode::Solo {
        tier_slots.push(("Worker tier", &setup.worker_harness, &setup.worker_model));
    }
    for (slot_label, harness_id, model_val) in tier_slots {
        let selected = idx == setup.model_selected;
        let inherited = setup
            .configured
            .iter()
            .find(|(id, _)| id == harness_id)
            .and_then(|(_, h)| h.default_model())
            .unwrap_or("agent default");
        let display = if model_val.trim().is_empty() {
            format!("↳ inherits {inherited}")
        } else {
            model_val.to_owned()
        };
        lines.push(full_row(
            selected,
            w,
            &format!("{slot_label} ({harness_id})"),
            &display,
            text_color(),
            if model_val.trim().is_empty() {
                text_muted_color()
            } else {
                user_color()
            },
        ));
        model_line_indexes.push((idx, lines.len() - 1, None));
        idx += 1;
    }

    let view_h = inner.height as usize;
    let max_scroll = lines.len().saturating_sub(view_h);
    let mut scroll = setup.model_scroll.min(max_scroll);
    if let Some((_, selected_line, _)) = model_line_indexes
        .iter()
        .find(|(row, _, _)| *row == setup.model_selected)
    {
        if *selected_line < scroll {
            scroll = *selected_line;
        } else if view_h > 0 && *selected_line >= scroll + view_h {
            scroll = (*selected_line + 1).saturating_sub(view_h).min(max_scroll);
        }
    }
    for (row, line_index, badge) in &model_line_indexes {
        if *line_index < scroll || *line_index >= scroll + view_h {
            continue;
        }
        let y = inner.y + (*line_index - scroll) as u16;
        hit_map.push_target(
            Rect::new(inner.x, y, inner.width.saturating_sub(1), 1),
            HitTarget::ModelSetupRow(*row),
        );
        if let Some((badge_x, badge_w)) = badge {
            hit_map.push_target(
                Rect::new(inner.x + *badge_x, y, *badge_w, 1),
                HitTarget::ModelSetupProbe(*row),
            );
        }
    }

    let visible: Vec<Line<'static>> = lines.iter().skip(scroll).take(view_h).cloned().collect();
    frame.render_widget(
        Paragraph::new(visible),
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
        lines.len(),
        view_h,
        scroll,
        state.active_scrollbar_drag == Some(ScrollZone::SetupModels),
    ) {
        hit_map.push_scrollbar(ScrollZone::SetupModels, sb);
    }
}
