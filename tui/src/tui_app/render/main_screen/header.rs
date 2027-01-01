use std::path::Path;

use acpc_core::TierCandidate;
use acpc_protocol::events::NextTurnSettings;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Modifier;
use ratatui::text::Span;
use ratatui::widgets::Paragraph;
use rust_i18n::t;
use unicode_width::UnicodeWidthStr;

use crate::strings::app;
use crate::tui_app::render::{keep_end, short_model_id, truncate_width};
use crate::tui_app::state::TuiState;
use crate::tui_app::theme::{text_muted_style, text_strong_style};
use crate::tui_app::ui_chrome::{HitMap, HitTarget, compose_lr_line};
use crate::tui_app::worker_display::worker_needs_approval;
use crate::worker_status::WorkerStatus;

const APP_NAME: &str = " acpc · ";
const BETWEEN_TIERS: &str = " → ";
const BETWEEN_COUNTS: &str = " · ";
const BETWEEN_FOLDER_AND_TIERS: usize = 2;

#[derive(Clone, Copy)]
enum TierDetail {
    ModelAndEffort,
    Model,
    ModelOfLeadOnly,
    Compact,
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
        TierDetail::Compact,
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
    if matches!(detail, TierDetail::LeadOnly) {
        return parts;
    }
    if let Some((text, target)) = live_worker_status(state, detail) {
        parts.push(TierPart::new(BETWEEN_TIERS, None));
        parts.push(TierPart::new(text, Some(target)));
        return parts;
    }
    let [middle, workers] = state.session.delegated_candidates();
    parts.extend(configured_tier_parts(middle, workers, detail));
    parts
}

fn live_worker_status(state: &TuiState, detail: TierDetail) -> Option<(String, HitTarget)> {
    let mut review = 0usize;
    let mut running = 0usize;
    let mut queued = 0usize;
    let mut waiting = 0usize;
    for node in state.streaming.workers.values() {
        if worker_needs_approval(state, node) {
            review += 1;
        } else {
            match node.status {
                WorkerStatus::Running => running += 1,
                WorkerStatus::Queued => queued += 1,
                WorkerStatus::Waiting => waiting += 1,
                WorkerStatus::Done | WorkerStatus::Failed | WorkerStatus::Cancelled => {}
            }
        }
    }
    let mut items = Vec::new();
    if running > 0 {
        items.push(
            t!(
                app::WORKERS_IN_STATE,
                count = running,
                state = t!(app::WORKER_STATUS_RUNNING)
            )
            .into_owned(),
        );
    }
    if review > 0 {
        items.push(t!(app::HEADER_REVIEW_COUNT, count = review).into_owned());
    }
    if queued > 0 {
        items.push(
            t!(
                app::WORKERS_IN_STATE,
                count = queued,
                state = t!(app::WORKER_STATUS_QUEUED)
            )
            .into_owned(),
        );
    }
    if waiting > 0 {
        items.push(
            t!(
                app::WORKERS_IN_STATE,
                count = waiting,
                state = t!(app::WORKER_STATUS_WAITING)
            )
            .into_owned(),
        );
    }
    if items.is_empty() {
        return None;
    }
    let target = if state.workers_pane_visible() {
        HitTarget::StatusWorkers
    } else {
        HitTarget::StatusFusion
    };
    let text = if matches!(detail, TierDetail::Compact) {
        items.into_iter().next().unwrap_or_default()
    } else {
        items.join(BETWEEN_COUNTS)
    };
    Some((text, target))
}

fn configured_tier_parts(
    middle: &[TierCandidate],
    workers: &[TierCandidate],
    detail: TierDetail,
) -> Vec<TierPart> {
    if middle.is_empty() && workers.is_empty() {
        return Vec::new();
    }
    let use_counts = matches!(detail, TierDetail::Compact) || middle.len() > 1 || workers.len() > 1;
    if use_counts {
        let mut labels = Vec::new();
        if let Some(label) = mid_count_label(middle.len()) {
            labels.push(label);
        }
        if let Some(label) = worker_count_label(workers.len()) {
            labels.push(label);
        }
        if labels.is_empty() {
            return Vec::new();
        }
        return vec![
            TierPart::new(BETWEEN_TIERS, None),
            TierPart::new(labels.join(BETWEEN_COUNTS), Some(HitTarget::StatusFusion)),
        ];
    }
    let mut parts = Vec::new();
    for candidates in [middle, workers] {
        if let Some(first) = candidates.first() {
            parts.push(TierPart::new(BETWEEN_TIERS, None));
            parts.push(TierPart::new(
                candidate_endpoint(first, detail),
                Some(HitTarget::StatusFusion),
            ));
        }
    }
    parts
}

fn mid_count_label(count: usize) -> Option<String> {
    match count {
        0 => None,
        1 => Some(t!(app::HEADER_MID_ONE).into_owned()),
        n => Some(t!(app::HEADER_MID_COUNT, count = n).into_owned()),
    }
}

fn worker_count_label(count: usize) -> Option<String> {
    match count {
        0 => None,
        1 => Some(t!(app::HEADER_WORKER_ONE).into_owned()),
        n => Some(t!(app::HEADER_WORKERS_COUNT, count = n).into_owned()),
    }
}

fn lead_parts(state: &TuiState, detail: TierDetail) -> Vec<TierPart> {
    let setup = state.session.cached_setup.as_ref();
    let harness = Some(state.session.harness.as_str())
        .filter(|harness| !harness.is_empty())
        .or_else(|| {
            let setup = setup?;
            setup.settings.lead_harness.as_deref()
        })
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
        .or_else(|| setup?.lead_model(harness));
    let effort = controls
        .thought_level_option()
        .and_then(|option| option.current_value_str())
        .filter(|effort| !effort.is_empty())
        .or_else(|| setup?.lead_effort(harness))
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

fn candidate_endpoint(candidate: &TierCandidate, detail: TierDetail) -> String {
    let (model, effort) = match detail {
        TierDetail::ModelAndEffort => (candidate.model_id.as_deref(), candidate.effort.as_deref()),
        TierDetail::Model => (candidate.model_id.as_deref(), None),
        TierDetail::ModelOfLeadOnly | TierDetail::Compact | TierDetail::LeadOnly => (None, None),
    };
    std::iter::once(candidate.harness_id.clone())
        .chain(model_and_effort(model, effort))
        .collect::<Vec<_>>()
        .join("/")
}

fn model_and_effort(model: Option<&str>, effort: Option<&str>) -> Option<String> {
    let parts = [model.map(short_model_id), effort]
        .into_iter()
        .flatten()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>();
    (!parts.is_empty()).then(|| parts.join("/"))
}
