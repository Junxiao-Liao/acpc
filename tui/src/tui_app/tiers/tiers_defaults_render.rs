use rust_i18n::t;
use unicode_width::UnicodeWidthStr;

use super::tiers_assignments_render::{limit_value, nested_label};
use super::tiers_rows::{FieldValue, LABEL_WIDTH, TiersRows};
use crate::strings::tiers;
use crate::tui_app::background::PendingOpKind;
use crate::tui_app::connect_form_render::model_count_label;
use crate::tui_app::state::TuiState;
use crate::tui_app::theme::spinner_frame;
use crate::tui_app::tiers_state::{HarnessDefaultDraft, TiersRow, TiersScreen};

pub(super) fn render_defaults_section(rows: &mut TiersRows<'_>, state: &TuiState) {
    rows.push_section_header(t!(tiers::SECTION_DEFAULTS).as_ref());
    let unlimited = rows.screen.unlimited_consumer_harnesses();
    for (index, (id, _)) in rows.screen.configured.iter().enumerate() {
        let name = nested_label(id, 1);
        let name_fits = name.width() < LABEL_WIDTH;
        let summary = harness_summary(state, rows.screen, index, id, !name_fits);
        let label = if name_fits {
            name
        } else {
            nested_label(&t!(tiers::FIELD_HARNESS), 1)
        };
        rows.push_text_field(TiersRow::HarnessDefaults(index), &label, &summary);
        if unlimited.contains(id) {
            rows.push_warning(t!(tiers::CONSUMER_WARNING).as_ref());
        }
        if rows.screen.shows_defaults(index) {
            render_harness_defaults(rows, index, id);
        }
    }
}

fn render_harness_defaults(rows: &mut TiersRows<'_>, index: usize, id: &str) {
    let screen = rows.screen;
    let (model, effort) = default_of(screen, id);
    rows.push_text_field(
        TiersRow::DefaultModel(index),
        &nested_label(&t!(tiers::FIELD_MODEL), 2),
        &FieldValue::or_fallback(model, t!(tiers::EFFORT_DEFAULT)),
    );
    rows.push_text_field(
        TiersRow::DefaultEffort(index),
        &nested_label(&t!(tiers::FIELD_EFFORT), 2),
        &FieldValue::or_fallback(effort, t!(tiers::EFFORT_DEFAULT)),
    );
    if screen.draft.uses_limits() {
        render_harness_limits(rows, index, id);
    }
    let count = screen.harness_models.get(id).map_or(0, Vec::len);
    let label = if count > 0 {
        format!("{} ({})", t!(tiers::PROBE_MODELS), model_count_label(count))
    } else {
        t!(tiers::PROBE_MODELS).into_owned()
    };
    rows.push_action(TiersRow::ProbeModels(index), &label, 2);
}

fn render_harness_limits(rows: &mut TiersRows<'_>, index: usize, id: &str) {
    let screen = rows.screen;
    rows.push_text_field(
        TiersRow::HarnessLimit(index),
        &nested_label(&t!(tiers::FIELD_LIMIT), 2),
        &limit_value(screen.draft.limit(id, None)),
    );
    for other in screen.draft.other_model_limits(id) {
        let Some(limit) = screen.draft.concurrency_limits.get(other) else {
            continue;
        };
        let model = limit.model_id.as_deref().unwrap_or_default();
        let value = match limit_value(limit.max_concurrent) {
            FieldValue::Set(text) => FieldValue::Set(format!("{model} · {text}")),
            FieldValue::Fallback(text) => FieldValue::Fallback(format!("{model} · {text}")),
        };
        rows.push_text_field(
            TiersRow::OtherLimit(other),
            &nested_label(&t!(tiers::FIELD_MODEL_LIMIT), 2),
            &value,
        );
    }
}

fn default_of<'a>(screen: &'a TiersScreen, id: &str) -> (&'a str, &'a str) {
    screen
        .draft
        .defaults
        .get(id)
        .map_or(("", ""), |HarnessDefaultDraft { model, effort }| {
            (model.as_str(), effort.as_str())
        })
}

fn harness_summary(
    state: &TuiState,
    screen: &TiersScreen,
    index: usize,
    id: &str,
    with_name: bool,
) -> FieldValue {
    let (model, effort) = default_of(screen, id);
    let limit = screen.draft.limit(id, None);
    let uses_limit = screen.draft.uses_limits();
    let defaults = [
        Some(if model.is_empty() {
            t!(tiers::DEFAULT_MODEL).into_owned()
        } else {
            model.to_owned()
        }),
        (!effort.is_empty()).then(|| effort.to_owned()),
        uses_limit.then(|| limit_value(limit).text()),
    ];
    let loading = matches!(
        state.pending_op_kind(),
        Some(PendingOpKind::ProbingHarness(probed)) if probed == id
    )
    .then(|| t!(tiers::PROBING, spin = spinner_frame(state.viewport.tick)).into_owned());
    let is_opened = screen.shows_defaults(index);
    let shown = with_name
        .then(|| id.to_owned())
        .into_iter()
        .chain(defaults.into_iter().flatten().filter(|_| !is_opened))
        .chain(loading)
        .collect::<Vec<_>>()
        .join(" · ");
    if with_name || !model.is_empty() || !effort.is_empty() || (uses_limit && limit > 0) {
        FieldValue::Set(shown)
    } else {
        FieldValue::Fallback(shown)
    }
}
