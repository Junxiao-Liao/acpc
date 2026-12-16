use acpc_core::TierMode;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use crate::tui_app::background::PendingOpKind;
use crate::tui_app::overlay_state::SetupScreen;
use crate::tui_app::state::TuiState;
use crate::tui_app::theme::{
    ACCENT, SPINNER, TEXT, TEXT_MUTED, TEXT_STRONG, TOOL_COLOR, USER_COLOR, WARN_COLOR,
};
use crate::tui_app::ui_chrome::{HitMap, HitTarget, full_row, panel_block};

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

    let w = inner.width.saturating_sub(1) as usize;
    let mut lines: Vec<Line<'static>> = Vec::new();
    let mut row_y = inner.y;
    let mut idx = 0usize;

    lines.push(Line::from(Span::styled(
        "  Harness defaults (Enter pick · p probe · Backspace clear)",
        Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
    )));
    row_y += 1;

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
        lines.push(full_row(
            selected,
            w,
            &format!("Harness: {id}"),
            &right,
            TEXT_STRONG,
            if harness.default_model.is_some() {
                USER_COLOR
            } else {
                TEXT_MUTED
            },
        ));
        hit_map.push_target(
            Rect::new(inner.x, row_y, inner.width.saturating_sub(12), 1),
            HitTarget::ModelSetupRow(idx),
        );
        hit_map.push_target(
            Rect::new(inner.x + inner.width.saturating_sub(12), row_y, 11, 1),
            HitTarget::ModelSetupProbe(idx),
        );
        row_y += 1;
        idx += 1;
    }

    lines.push(Line::raw(""));
    lines.push(Line::from(Span::styled(
        format!(
            "  {} tier overrides (inherits harness default when blank)",
            setup.tier_mode.label()
        ),
        Style::default().fg(TOOL_COLOR).add_modifier(Modifier::BOLD),
    )));
    row_y += 2;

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
            TEXT,
            if model_val.trim().is_empty() {
                TEXT_MUTED
            } else {
                USER_COLOR
            },
        ));
        hit_map.push_target(
            Rect::new(inner.x, row_y, inner.width.saturating_sub(1), 1),
            HitTarget::ModelSetupRow(idx),
        );
        row_y += 1;
        idx += 1;
    }

    frame.render_widget(Paragraph::new(lines), inner);
}
