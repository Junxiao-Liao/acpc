use rust_i18n::t;

use super::tiers_rows::TiersRows;
use crate::strings::tiers;
use crate::tui_app::background::PendingOpKind;
use crate::tui_app::state::TuiState;
use crate::tui_app::theme::{accent_color, spinner_frame, text_muted_style};
use crate::tui_app::tiers_state::TiersRow;
use crate::tui_app::ui_chrome::button_span;

pub(super) fn render_defaults_section(rows: &mut TiersRows<'_>, state: &TuiState) {
    rows.push_section_header(t!(tiers::SECTION_DEFAULTS).as_ref());
    for (index, (id, _)) in rows.screen.configured.iter().enumerate() {
        render_harness_defaults(rows, state, index, id);
    }
}

fn render_harness_defaults(rows: &mut TiersRows<'_>, state: &TuiState, index: usize, id: &str) {
    let screen = rows.screen;
    let stale = screen.catalog_stale(id);
    rows.push_text(harness_header(state, id, stale), text_muted_style());

    let (model, effort) = screen.draft.defaults.get(id).map_or(("", ""), |default| {
        (default.model.as_str(), default.effort.as_str())
    });
    rows.push_model_field(
        TiersRow::DefaultModel(index),
        model,
        t!(tiers::AGENT_DEFAULT).into_owned(),
    );
    rows.push_effort_field(
        TiersRow::DefaultEffort(index),
        effort,
        !screen.effort_options_for_default(index).is_empty(),
    );
    if stale {
        let row = TiersRow::ProbeModels(index);
        let button = button_span(
            t!(tiers::PROBE_MODELS).as_ref(),
            rows.is_focused(row),
            accent_color(),
        );
        rows.push_button(row, button);
    }
}

fn harness_header(state: &TuiState, id: &str, stale: bool) -> String {
    let probing = matches!(
        state.pending_op_kind(),
        Some(PendingOpKind::ProbingHarness(probing_id)) if probing_id == id
    );
    if probing {
        let spin = spinner_frame(state.viewport.tick);
        format!("  {id}{}", t!(tiers::PROBING_SUFFIX, spin = spin))
    } else if stale {
        format!("  {id}{}", t!(tiers::NO_MODELS_CACHED))
    } else {
        format!("  {id}")
    }
}
