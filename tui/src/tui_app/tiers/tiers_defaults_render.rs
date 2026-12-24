use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use rust_i18n::t;

use super::tiers_render::{
    LABEL_W, RowHit, note_focus, push_line_hit, row_focused, section_header,
};
use crate::strings::tiers;
use crate::tui_app::background::PendingOpKind;
use crate::tui_app::state::TuiState;
use crate::tui_app::theme::{
    SPINNER, accent_color, on_accent_color, surface_bg, text_color, text_muted_style,
};
use crate::tui_app::tiers_state::{TiersRow, TiersScreen};
use crate::tui_app::ui_chrome::{HitTarget, button_span, styled_field_row};

pub(super) fn render_defaults_section(
    state: &TuiState,
    screen: &TiersScreen,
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
        let mut header = format!("  {id}");
        if probing {
            let spin = SPINNER[(state.viewport.tick as usize) % SPINNER.len()];
            header.push_str(t!(tiers::PROBING_SUFFIX, spin = spin).as_ref());
        } else if stale {
            header.push_str(t!(tiers::NO_MODELS_CACHED).as_ref());
        }
        lines.push(Line::from(Span::styled(header, text_muted_style())));

        let draft_default = screen.draft.defaults.get(id).cloned().unwrap_or(
            crate::tui_app::tiers_state::HarnessDefaultDraft {
                model: String::new(),
                effort: String::new(),
            },
        );

        let model_row = TiersRow::DefaultModel(index);
        let focused = row_focused(screen, model_row);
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
        note_focus(screen, model_row, lines, focused_line);
        push_line_hit(hits, lines, HitTarget::TiersRow(model_row));

        let effort_row = TiersRow::DefaultEffort(index);
        let focused = row_focused(screen, effort_row);
        let display = if draft_default.effort.is_empty() {
            t!(tiers::EFFORT_DEFAULT).into_owned()
        } else {
            draft_default.effort.clone()
        };
        let step_hint = t!(tiers::HINT_STEP);
        let hint = if focused && !screen.effort_options_for_default(index).is_empty() {
            step_hint.as_ref()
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
                !draft_default.effort.is_empty(),
            )],
            hint,
        ));
        note_focus(screen, effort_row, lines, focused_line);
        push_line_hit(hits, lines, HitTarget::TiersRow(effort_row));

        if stale {
            let probe_row = TiersRow::ProbeModels(index);
            let focused = row_focused(screen, probe_row);
            lines.push(Line::from(vec![
                Span::styled(" ".repeat(LABEL_W + 2), Style::default().bg(surface_bg())),
                button_span(t!(tiers::PROBE_MODELS).as_ref(), focused, accent_color()),
            ]));
            note_focus(screen, probe_row, lines, focused_line);
            push_line_hit(hits, lines, HitTarget::TiersRow(probe_row));
        }
    }
}

pub(super) fn value_span(text: &str, focused: bool, set: bool) -> Span<'static> {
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
