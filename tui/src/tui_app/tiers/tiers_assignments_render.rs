use acpc_protocol::orchestration::Tier;
use ratatui::style::Style;
use ratatui::text::Span;
use rust_i18n::t;

use super::tiers_rows::{FieldValue, TiersRows};
use crate::strings::tiers;
use crate::tui_app::theme::{
    accent_color, filled_style, surface_bg, text_color, text_strong_style,
};
use crate::tui_app::tiers_state::{CandidateSlot, TiersRow, TiersScreen};

pub(super) fn render_assignments_section(rows: &mut TiersRows<'_>) {
    let screen = rows.screen;
    for tier in screen.draft.active_tiers() {
        if tier != Tier::Lead {
            rows.push_blank();
        }
        render_tier(rows, tier);
    }
}

fn render_tier(rows: &mut TiersRows<'_>, tier: Tier) {
    let screen = rows.screen;
    rows.push_text(format!("  {}", tier.label()), text_strong_style());
    for index in 0..screen.draft.candidates(tier).len() {
        render_candidate(rows, CandidateSlot { tier, index });
    }
    if tier != Tier::Lead {
        rows.push_action(
            TiersRow::AddCandidate(tier),
            t!(tiers::ADD_CANDIDATE).as_ref(),
            1,
        );
    }
}

fn render_candidate(rows: &mut TiersRows<'_>, slot: CandidateSlot) {
    let screen = rows.screen;
    let several = screen.draft.has_several_candidates(slot.tier);
    let Some(candidate) = screen.draft.candidate(slot) else {
        return;
    };
    if several {
        rows.push_text_field(
            TiersRow::Candidate(slot),
            &nested_label(
                &t!(
                    tiers::INTELLIGENCE_VALUE,
                    intelligence = candidate.intelligence
                ),
                1,
            ),
            &FieldValue::Set(candidate_summary(screen, slot)),
        );
        if screen.draft.repeats_earlier_candidate(slot) {
            rows.push_warning(t!(tiers::REPEATED_CANDIDATE).as_ref());
        }
    }
    if !screen.shows_details(slot) {
        return;
    }
    let depth = if several { 2 } else { 1 };
    render_composition(rows, slot, depth);
    if screen.has_own_limit(slot) {
        let model = candidate.model_id.as_deref();
        rows.push_text_field(
            TiersRow::CandidateLimit(slot),
            &nested_label(&t!(tiers::FIELD_MODEL_LIMIT), depth),
            &limit_value(screen.draft.limit(&candidate.harness_id, model)),
        );
    }
    if several {
        rows.push_action(
            TiersRow::RemoveCandidate(slot),
            t!(tiers::REMOVE_CANDIDATE).as_ref(),
            depth,
        );
    }
}

fn render_composition(rows: &mut TiersRows<'_>, slot: CandidateSlot, depth: usize) {
    let screen = rows.screen;
    rows.push_text_field(
        TiersRow::TierHarness(slot),
        &nested_label(&t!(tiers::FIELD_HARNESS), depth),
        &FieldValue::or_fallback(screen.draft.harness(slot), t!(tiers::NONE_CONFIGURED)),
    );
    if let Some(dropdown) = screen.dropdown
        && dropdown.slot == slot
    {
        render_harness_dropdown(rows, slot, dropdown.selected);
    }
    rows.push_text_field(
        TiersRow::TierModel(slot),
        &nested_label(&t!(tiers::FIELD_MODEL), depth),
        &FieldValue::or_fallback(screen.draft.model(slot), inherit_preview(screen, slot)),
    );
    rows.push_text_field(
        TiersRow::TierEffort(slot),
        &nested_label(&t!(tiers::FIELD_EFFORT), depth),
        &FieldValue::or_fallback(screen.draft.effort(slot), t!(tiers::EFFORT_DEFAULT)),
    );
}

pub(super) fn nested_label(label: &str, depth: usize) -> String {
    format!("{}{label}", "  ".repeat(depth))
}

pub(super) fn limit_value(max_concurrent: u32) -> FieldValue {
    if max_concurrent == 0 {
        FieldValue::Fallback(t!(tiers::NO_LIMIT).into_owned())
    } else {
        FieldValue::Set(t!(tiers::LIMIT_VALUE, max = max_concurrent).into_owned())
    }
}

fn candidate_summary(screen: &TiersScreen, slot: CandidateSlot) -> String {
    let draft = &screen.draft;
    let model = [draft.model(slot), default_model(screen, slot)]
        .into_iter()
        .find(|model| !model.is_empty())
        .map(str::to_owned);
    let effort = match draft.effort(slot) {
        "" => None,
        effort => Some(t!(tiers::EFFORT_VALUE, effort = effort).into_owned()),
    };
    let limit = match draft.limit(draft.harness(slot), Some(draft.model(slot))) {
        0 => None,
        max => Some(t!(tiers::LIMIT_VALUE, max = max).into_owned()),
    };
    [Some(draft.harness(slot).to_owned()), model, effort, limit]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ")
}

fn default_model(screen: &TiersScreen, slot: CandidateSlot) -> &str {
    screen
        .draft
        .defaults
        .get(screen.draft.harness(slot))
        .map_or("", |default| default.model.as_str())
}

fn inherit_preview(screen: &TiersScreen, slot: CandidateSlot) -> String {
    match default_model(screen, slot) {
        "" => t!(tiers::INHERIT_HARNESS_DEFAULT).into_owned(),
        model => t!(tiers::INHERIT_MODEL, model = model).into_owned(),
    }
}

fn render_harness_dropdown(rows: &mut TiersRows<'_>, slot: CandidateSlot, selected: usize) {
    let screen = rows.screen;
    let assigned = screen.draft.harness(slot);
    for (index, (name, _)) in screen.configured.iter().enumerate() {
        let marker = if name == assigned { "● " } else { "  " };
        let style = if index == selected {
            filled_style(accent_color())
        } else {
            Style::default().fg(text_color()).bg(surface_bg())
        };
        rows.push_dropdown_option(index, Span::styled(format!("{marker}{name}"), style));
    }
}
