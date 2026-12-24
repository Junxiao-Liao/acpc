use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};
use ratatui::text::Span;
use ratatui::widgets::{Block, Paragraph};
use unicode_width::UnicodeWidthStr;

use super::main_screen::render_main_screen;
use crate::tui_app::overlay_state::Overlay;
use crate::tui_app::render_overlays::render_overlay;
use crate::tui_app::screen_selection::apply_screen_highlight;
use crate::tui_app::state::{RenderMetrics, TuiState};
use crate::tui_app::theme::{SPINNER, canvas_bg};
use crate::tui_app::ui_chrome::HitMap;
use crate::tui_app::ui_hover::apply_hover_highlight;

pub(crate) fn draw(frame: &mut Frame<'_>, state: &TuiState, metrics: &mut RenderMetrics) {
    metrics.hit_map = HitMap::default();
    let area = frame.area();
    metrics.screen_area = area;
    if area.width < 12 || area.height < 6 {
        return;
    }
    frame.render_widget(
        Block::default().style(Style::default().bg(canvas_bg())),
        area,
    );

    if !state
        .overlay
        .overlay
        .as_ref()
        .is_some_and(hides_main_screen)
    {
        render_main_screen(frame, area, state, metrics);
    }
    if let Some(overlay) = &state.overlay.overlay {
        render_overlay(frame, area, state, overlay, &mut metrics.hit_map);
    }

    metrics.frame_buffer = Some(frame.buffer_mut().clone());
    if state.viewport.screen_selection.is_some() {
        apply_screen_highlight(frame.buffer_mut(), state.viewport.screen_selection.as_ref());
    }
    apply_hover_highlight(
        frame.buffer_mut(),
        &metrics.hit_map,
        state.viewport.hover_target.as_ref(),
    );
}

fn hides_main_screen(overlay: &Overlay) -> bool {
    match overlay {
        Overlay::ModelPicker(picker) => picker
            .return_overlay
            .as_deref()
            .is_some_and(is_fullscreen_overlay),
        other => is_fullscreen_overlay(other),
    }
}

pub(super) fn is_fullscreen_overlay(overlay: &Overlay) -> bool {
    matches!(
        overlay,
        Overlay::Tiers(_)
            | Overlay::Connect(_)
            | Overlay::Help { .. }
            | Overlay::WorkerInspector { .. }
    )
}

pub(crate) fn spinner_frame(state: &TuiState) -> &'static str {
    SPINNER
        .get((state.viewport.tick as usize) % SPINNER.len())
        .copied()
        .unwrap_or_default()
}

pub(crate) fn render_hairline(frame: &mut Frame<'_>, area: Rect, color: Color) {
    if area.height == 0 {
        return;
    }
    frame.render_widget(
        Paragraph::new(Span::styled(
            "─".repeat(area.width as usize),
            Style::default().fg(color),
        )),
        area,
    );
}

pub(crate) fn truncate_width(text: &str, width: usize) -> String {
    if width == 0 {
        return String::new();
    }
    if text.width() <= width {
        return text.to_owned();
    }
    if width == 1 {
        return "…".to_owned();
    }
    let mut out = String::new();
    let mut used = 0usize;
    for ch in text.chars() {
        let ch_w = unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0);
        if used + ch_w + 1 > width {
            break;
        }
        out.push(ch);
        used += ch_w;
    }
    out.push('…');
    out
}

fn tier_preference<'a>(
    state: &'a TuiState,
    tier: acpc_protocol::orchestration::Tier,
    harness: &str,
) -> Option<&'a acpc_core::TierPreferenceValues> {
    state
        .session
        .cached_setup
        .as_ref()?
        .tier_preferences
        .iter()
        .find(|((pref_tier, pref_harness), _)| {
            *pref_tier == tier && pref_harness.as_str() == harness
        })
        .map(|(_, values)| values)
}

pub(super) fn configured_tier_model<'a>(
    state: &'a TuiState,
    tier: acpc_protocol::orchestration::Tier,
    harness: &str,
    active: Option<&'a str>,
) -> Option<&'a str> {
    active
        .filter(|model| !model.is_empty())
        .or_else(|| {
            tier_preference(state, tier, harness)
                .and_then(|preference| preference.model_id.as_deref())
                .filter(|model| !model.is_empty())
        })
        .or_else(|| {
            let settings = &state.session.cached_setup.as_ref()?.settings;
            let (configured_harness, model) = match tier {
                acpc_protocol::orchestration::Tier::Lead => {
                    (&settings.lead_harness, &settings.lead_model)
                }
                acpc_protocol::orchestration::Tier::Middle => {
                    (&settings.middle_harness, &settings.middle_model)
                }
                acpc_protocol::orchestration::Tier::Worker => {
                    (&settings.worker_harness, &settings.worker_model)
                }
            };
            (configured_harness.as_deref() == Some(harness))
                .then_some(model.as_deref())
                .flatten()
                .filter(|value| !value.is_empty())
        })
}

pub(super) fn harness_default_model<'a>(state: &'a TuiState, harness: &str) -> Option<&'a str> {
    state
        .session
        .cached_setup
        .as_ref()?
        .harnesses
        .iter()
        .find(|(id, _)| id.as_str() == harness)
        .and_then(|(_, harness)| harness.default_model())
}

pub(super) fn configured_tier_effort<'a>(
    state: &'a TuiState,
    tier: acpc_protocol::orchestration::Tier,
    harness: &str,
) -> Option<&'a str> {
    tier_preference(state, tier, harness)
        .and_then(|preference| preference.effort.as_deref())
        .filter(|effort| !effort.is_empty())
}

fn short_model_id(model: &str) -> &str {
    model
        .rsplit('/')
        .next()
        .filter(|part| !part.is_empty())
        .unwrap_or(model)
}

pub(super) fn compact_endpoint(harness: &str, model: Option<&str>, effort: Option<&str>) -> String {
    let mut out = harness.to_owned();
    if let Some(model) = model.filter(|value| !value.is_empty()) {
        out.push(':');
        out.push_str(short_model_id(model));
    }
    if let Some(effort) = effort.filter(|value| !value.is_empty()) {
        out.push('/');
        out.push_str(effort);
    }
    out
}
