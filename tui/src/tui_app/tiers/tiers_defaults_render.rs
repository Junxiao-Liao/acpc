use std::borrow::Cow;

use rust_i18n::t;
use unicode_width::UnicodeWidthStr;

use super::tiers_assignments_render::{limit_value, nested_label, step_hint};
use super::tiers_rows::{FieldValue, LABEL_WIDTH, TiersRows};
use crate::strings::tiers;
use crate::tui_app::background::PendingOpKind;
use crate::tui_app::state::TuiState;
use crate::tui_app::theme::{spinner_frame, text_muted_style};
use crate::tui_app::tiers_state::{HarnessDefaultDraft, TiersRow, TiersScreen};

pub(super) fn render_defaults_section(rows: &mut TiersRows<'_>, state: &TuiState) {
    rows.push_section_header(t!(tiers::SECTION_DEFAULTS).as_ref());
    rows.push_wrapped(2, t!(tiers::HELPER_DEFAULTS).as_ref(), text_muted_style());
    for (index, (id, _)) in rows.screen.configured.iter().enumerate() {
        let summary = harness_summary(state, rows.screen, id);
        let (label, summary) = if id.width() < LABEL_WIDTH {
            (Cow::Borrowed(id.as_str()), summary)
        } else {
            (t!(tiers::FIELD_HARNESS), format!("{id} · {summary}"))
        };
        rows.push_text_field(
            TiersRow::HarnessDefaults(index),
            label.as_ref(),
            &FieldValue::Set(summary),
            t!(tiers::HINT_OPEN).as_ref(),
        );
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
        &nested_label(&t!(tiers::FIELD_MODEL), 1),
        &FieldValue::or_fallback(model, t!(tiers::AGENT_DEFAULT)),
        t!(tiers::HINT_PICK).as_ref(),
    );
    let can_step = !screen.effort_options_for_default(index).is_empty();
    rows.push_text_field(
        TiersRow::DefaultEffort(index),
        &nested_label(&t!(tiers::FIELD_EFFORT), 1),
        &FieldValue::or_fallback(effort, t!(tiers::EFFORT_DEFAULT)),
        step_hint(can_step).as_ref(),
    );
    rows.push_text_field(
        TiersRow::HarnessLimit(index),
        &nested_label(&t!(tiers::FIELD_LIMIT), 1),
        &limit_value(screen.draft.limit(id, None)),
        t!(tiers::HINT_STEP).as_ref(),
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
            &nested_label(&t!(tiers::FIELD_MODEL_LIMIT), 1),
            &value,
            t!(tiers::HINT_STEP).as_ref(),
        );
    }
    if screen.catalog_stale(id) {
        rows.push_action(
            TiersRow::ProbeModels(index),
            t!(tiers::PROBE_MODELS).as_ref(),
            1,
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

fn harness_summary(state: &TuiState, screen: &TiersScreen, id: &str) -> String {
    let (model, effort) = default_of(screen, id);
    let probing = matches!(
        state.pending_op_kind(),
        Some(PendingOpKind::ProbingHarness(probing_id)) if probing_id == id
    );
    let limit = match screen.draft.limit(id, None) {
        0 => t!(tiers::NO_LIMIT),
        max => t!(tiers::LIMIT_VALUE, max = max),
    };
    let models = if probing {
        let spin = spinner_frame(state.viewport.tick);
        Some(t!(tiers::PROBING, spin = spin).into_owned())
    } else {
        screen
            .catalog_stale(id)
            .then(|| t!(tiers::NO_MODELS_CACHED).into_owned())
    };
    [
        Some(if model.is_empty() {
            t!(tiers::DEFAULT_MODEL).into_owned()
        } else {
            model.to_owned()
        }),
        (!effort.is_empty()).then(|| t!(tiers::EFFORT_VALUE, effort = effort).into_owned()),
        Some(limit.into_owned()),
        models,
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" · ")
}
