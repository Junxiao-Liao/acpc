use std::path::Path;

use acpc_core::{TierCandidate, TierMode};
use acpc_protocol::events::NextTurnSettings;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Modifier;
use ratatui::text::Span;
use ratatui::widgets::Paragraph;
use rust_i18n::t;
use unicode_width::UnicodeWidthStr;

use crate::strings::app;
use crate::tui_app::render::{
    configured_lead_effort, configured_lead_model, harness_default_model, keep_end, short_model_id,
    truncate_width,
};
use crate::tui_app::state::TuiState;
use crate::tui_app::theme::{text_muted_style, text_strong_style};
use crate::tui_app::ui_chrome::{HitMap, HitTarget, compose_lr_line};

const APP_NAME: &str = " acpc · ";
const BETWEEN_TIERS: &str = " → ";
const BETWEEN_FOLDER_AND_TIERS: usize = 2;

#[derive(Clone, Copy)]
enum TierDetail {
    ModelAndEffort,
    Model,
    ModelOfLeadOnly,
    LeadOnly,
}

struct TierPart {
    text: String,
    target: Option<HitTarget>,
}

impl TierPart {
    fn new(text: impl Into<String>, target: Option<HitTarget>) -> Self {
        Self {
            text: text.into(),
            target,
        }
    }
}

pub(super) fn render_header(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &TuiState,
    hit_map: &mut HitMap,
) {
    let right_edge = area.right().saturating_sub(1);
    let width = usize::from(area.width).saturating_sub(1);
    let folder = state.session.local_cwd.as_path();
    let tiers_width = width
        .saturating_sub(APP_NAME.width() + folder_name_width(folder, width))
        .saturating_sub(BETWEEN_FOLDER_AND_TIERS);
    let tiers = tiers_that_fit(state, tiers_width);
    let used = parts_width(&tiers).min(tiers_width);
    let folder_width = width.saturating_sub(APP_NAME.width() + BETWEEN_FOLDER_AND_TIERS + used);
    let left = format!(
        "{APP_NAME}{}",
        keep_end(&folder.display().to_string(), folder_width)
    );
    let mut column = right_edge.saturating_sub(used as u16);
    let mut spans = Vec::with_capacity(tiers.len());
    for part in tiers {
        let room = usize::from(right_edge.saturating_sub(column));
        let text = truncate_width(&part.text, room);
        let part_width = text.width() as u16;
        if let Some(target) = part.target {
            hit_map.push_target(Rect::new(column, area.y, part_width, 1), target);
        }
        spans.push(Span::styled(text, text_muted_style()));
        column += part_width;
    }
    let left = Span::styled(left, text_strong_style().add_modifier(Modifier::BOLD));
    frame.render_widget(
        Paragraph::new(compose_lr_line(vec![left], spans, area.width.into())),
        area,
    );
}

fn folder_name_width(folder: &Path, width: usize) -> usize {
    folder
        .file_name()
        .map_or(1, |name| name.to_string_lossy().width() + 2)
        .min(width / 3)
}

fn tiers_that_fit(state: &TuiState, width: usize) -> Vec<TierPart> {
    [
        TierDetail::ModelAndEffort,
        TierDetail::Model,
        TierDetail::ModelOfLeadOnly,
    ]
    .into_iter()
    .map(|detail| tier_parts(state, detail))
    .find(|parts| parts_width(parts) <= width)
    .unwrap_or_else(|| tier_parts(state, TierDetail::LeadOnly))
}

fn parts_width(parts: &[TierPart]) -> usize {
    parts.iter().map(|part| part.text.width()).sum()
}

fn tier_parts(state: &TuiState, detail: TierDetail) -> Vec<TierPart> {
    let mut parts = lead_parts(state, detail);
    if !matches!(detail, TierDetail::LeadOnly) {
        for candidates in delegated_candidates(state) {
            if let Some(text) = candidates_label(candidates, detail) {
                parts.push(TierPart::new(BETWEEN_TIERS, None));
                parts.push(TierPart::new(text, Some(HitTarget::StatusFusion)));
            }
        }
    }
    parts
}

fn lead_parts(state: &TuiState, detail: TierDetail) -> Vec<TierPart> {
    let settings = state
        .session
        .cached_setup
        .as_ref()
        .map(|setup| &setup.settings);
    let harness = Some(state.session.harness.as_str())
        .filter(|harness| !harness.is_empty())
        .or_else(|| settings.and_then(|settings| settings.lead_harness.as_deref()))
        .filter(|harness| !harness.is_empty());
    let Some(harness) = harness else {
        return vec![TierPart::new(
            t!(app::NO_HARNESS),
            Some(HitTarget::StatusHarnesses),
        )];
    };
    let controls = &state.session.controls;
    let model = controls
        .current_model
        .as_deref()
        .filter(|model| !model.is_empty())
        .or_else(|| configured_lead_model(state, harness))
        .or_else(|| harness_default_model(state, harness));
    let effort = controls
        .thought_level_option()
        .and_then(|option| option.current_value_str())
        .filter(|effort| !effort.is_empty())
        .or_else(|| configured_lead_effort(state, harness))
        .filter(|_| matches!(detail, TierDetail::ModelAndEffort));
    let mut parts = vec![TierPart::new(harness, Some(HitTarget::StatusHarnesses))];
    if let Some(model) = model_and_effort(model, effort) {
        parts.push(TierPart::new("/", None));
        parts.push(TierPart::new(model, Some(HitTarget::StatusModel)));
    }
    parts.extend(next_turn_part(&state.session.next_turn, detail));
    parts
}

fn next_turn_part(next: &NextTurnSettings, detail: TierDetail) -> Option<TierPart> {
    let model = next.model_id.as_deref();
    let effort = next
        .thought_level
        .as_deref()
        .filter(|_| matches!(detail, TierDetail::ModelAndEffort));
    let agent = match model {
        Some(_) => model_and_effort(model, effort),
        None => effort.map(str::to_owned),
    };
    let next = [next.harness_id.clone(), agent];
    let next = next.into_iter().flatten().collect::<Vec<_>>().join("/");
    (!next.is_empty()).then(|| {
        TierPart::new(
            t!(app::HEADER_NEXT_TURN, agent = next),
            Some(HitTarget::StatusModel),
        )
    })
}

fn delegated_candidates(state: &TuiState) -> [&[TierCandidate]; 2] {
    if let Some(active) = state.session.orchestration.as_ref() {
        return [&active.middle, &active.worker];
    }
    match state
        .session
        .cached_setup
        .as_ref()
        .map(|cached| &cached.settings)
    {
        Some(settings) if settings.tier_mode == TierMode::ThreeTier => {
            [&settings.middle_candidates, &settings.worker_candidates]
        }
        Some(settings) if settings.tier_mode == TierMode::TwoTier => {
            [&[], &settings.worker_candidates]
        }
        _ => [&[], &[]],
    }
}

fn candidates_label(candidates: &[TierCandidate], detail: TierDetail) -> Option<String> {
    let (first, others) = candidates.split_first()?;
    let (model, effort) = match detail {
        TierDetail::ModelAndEffort => (first.model_id.as_deref(), first.effort.as_deref()),
        TierDetail::Model => (first.model_id.as_deref(), None),
        TierDetail::ModelOfLeadOnly | TierDetail::LeadOnly => (None, None),
    };
    let endpoint = std::iter::once(first.harness_id.clone())
        .chain(model_and_effort(model, effort))
        .collect::<Vec<_>>()
        .join("/");
    Some(if others.is_empty() {
        endpoint
    } else {
        format!("{endpoint} +{}", others.len())
    })
}

fn model_and_effort(model: Option<&str>, effort: Option<&str>) -> Option<String> {
    let parts = [model.map(short_model_id), effort]
        .into_iter()
        .flatten()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>();
    (!parts.is_empty()).then(|| parts.join("/"))
}
