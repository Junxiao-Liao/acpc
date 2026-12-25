use std::borrow::Cow;

use acpc_protocol::orchestration::Tier;
use ratatui::style::{Modifier, Style};
use ratatui::text::Span;
use rust_i18n::t;

use super::tiers_rows::{FieldValue, TiersRows, value_span};
use crate::strings::tiers;
use crate::tui_app::theme::{
    accent_color, on_accent_color, surface_bg, text_color, text_muted_style, text_strong_style,
    warn_color,
};
use crate::tui_app::tiers_state::{CandidateSlot, TiersRow, TiersScreen};

pub(super) fn render_assignments_section(rows: &mut TiersRows<'_>) {
    rows.push_section_header(t!(tiers::SECTION_ASSIGNMENTS).as_ref());
    let screen = rows.screen;
    for tier in screen.draft.active_tiers() {
        if tier != Tier::Lead {
            rows.push_blank();
        }
        render_tier(rows, tier);
    }
    let unlimited = screen.unlimited_consumer_harnesses();
    if !unlimited.is_empty() {
        rows.push_blank();
        rows.push_wrapped(
            2,
            t!(tiers::CONSUMER_WARNING, harnesses = unlimited.join(", ")).as_ref(),
            Style::default().fg(warn_color()),
        );
    }
}

fn render_tier(rows: &mut TiersRows<'_>, tier: Tier) {
    let screen = rows.screen;
    rows.push_text(format!("  {}", tier.label()), text_strong_style());
    if screen.draft.has_several_candidates(tier) {
        rows.push_wrapped(
            4,
            t!(tiers::HELPER_INTELLIGENCE).as_ref(),
            text_muted_style(),
        );
    }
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
            t!(tiers::HINT_STEP_INTELLIGENCE).as_ref(),
        );
        if screen.draft.repeats_earlier_candidate(slot) {
            rows.push_note(t!(tiers::REPEATED_CANDIDATE).as_ref());
        }
    }
    if !screen.shows_details(slot) {
        return;
    }
    let depth = if several { 2 } else { 1 };
    render_composition(rows, slot, depth);
    if several {
        let row = TiersRow::CandidateIntelligence(slot);
        let intelligence = candidate.intelligence.to_string();
        let focused = rows.is_focused(row);
        rows.push_field(
            row,
            &nested_label(&t!(tiers::FIELD_INTELLIGENCE), depth),
            vec![value_span(&intelligence, focused, true)],
            t!(tiers::HINT_STEP).as_ref(),
        );
    }
    if screen.has_own_limit(slot) {
        let model = candidate.model_id.as_deref();
        rows.push_text_field(
            TiersRow::CandidateLimit(slot),
            &nested_label(&t!(tiers::FIELD_MODEL_LIMIT), depth),
            &limit_value(screen.draft.limit(&candidate.harness_id, model)),
            t!(tiers::HINT_STEP).as_ref(),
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
        t!(tiers::HINT_PICK_STEP).as_ref(),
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
        t!(tiers::HINT_PICK).as_ref(),
    );
    let can_step = !screen.effort_options_for_candidate(slot).is_empty();
    rows.push_text_field(
        TiersRow::TierEffort(slot),
        &nested_label(&t!(tiers::FIELD_EFFORT), depth),
        &FieldValue::or_fallback(screen.draft.effort(slot), t!(tiers::EFFORT_DEFAULT)),
        step_hint(can_step).as_ref(),
    );
}

pub(super) fn step_hint(can_step: bool) -> Cow<'static, str> {
    if can_step {
        t!(tiers::HINT_STEP)
    } else {
        Cow::Borrowed("")
    }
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
    let model = match draft.model(slot) {
        "" => inherit_preview(screen, slot),
        model => model.to_owned(),
    };
    let effort = match draft.effort(slot) {
        "" => None,
        effort => Some(t!(tiers::EFFORT_VALUE, effort = effort).into_owned()),
    };
    let limit = match draft.limit(draft.harness(slot), Some(draft.model(slot))) {
        0 => None,
        max => Some(t!(tiers::LIMIT_VALUE, max = max).into_owned()),
    };
    [
        Some(draft.harness(slot).to_owned()),
        Some(model),
        effort,
        limit,
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" · ")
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
