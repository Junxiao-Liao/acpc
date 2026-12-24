use super::chrome_bars::{render_header, render_status_bar};
use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::Span;
use ratatui::widgets::{Block, Paragraph};
use unicode_width::UnicodeWidthStr;

use rust_i18n::t;

use crate::strings::app;
use crate::tui_app::commands::visible_slash_matches;
use crate::tui_app::overlay_state::Overlay;
use crate::tui_app::render_approval::{
    ApprovalRenderState, approval_height_for, render_approval_card,
};
use crate::tui_app::render_overlays::render_overlay;
use crate::tui_app::render_popups::{render_file_popup, render_slash_popup};
use crate::tui_app::render_transcript::render_body;
use crate::tui_app::screen_selection::apply_screen_highlight;
use crate::tui_app::state::{RenderMetrics, TuiState};
use crate::tui_app::theme::{accent_color, accent_style, border_color, border_focus_color};
use crate::tui_app::ui_chrome::{HitMap, HitTarget, ScrollZone};
use crate::tui_app::ui_hover::apply_hover_highlight;

pub(crate) fn draw(frame: &mut Frame<'_>, state: &TuiState, metrics: &mut RenderMetrics) {
    metrics.hit_map = HitMap::default();
    let area = frame.area();
    metrics.screen_area = area;
    if area.width < 12 || area.height < 6 {
        return;
    }
    frame.render_widget(
        Block::default().style(Style::default().bg(crate::tui_app::theme::canvas_bg())),
        area,
    );

    let picker_over_fullscreen = matches!(&state.overlay.overlay, Some(Overlay::ModelPicker(picker))
    if matches!(
        picker.return_overlay.as_deref(),
        Some(
            Overlay::Tiers(_)
                | Overlay::Connect(_)
                | Overlay::Help { .. }
                | Overlay::WorkerInspector { .. },
        )
    ));
    let fullscreen_overlay = picker_over_fullscreen
        || matches!(
            state.overlay.overlay,
            Some(
                Overlay::Tiers(_)
                    | Overlay::Connect(_)
                    | Overlay::Help { .. }
                    | Overlay::WorkerInspector { .. },
            )
        );
    if !fullscreen_overlay {
        let approval_height = state
            .overlay
            .pending_permissions
            .first()
            .map_or(0, |card| approval_height_for(area.width, card));
        let composer_max = (area.height / 3).clamp(1, 6) as usize;
        let composer_rows = state
            .composer
            .editor
            .visual_height(area.width as usize, composer_max);

        let vertical = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(1),
                Constraint::Length(1),
                Constraint::Min(4),
                Constraint::Length(approval_height),
                Constraint::Length(1),
                Constraint::Length(composer_rows),
                Constraint::Length(1),
            ])
            .split(area);

        let header_area = vertical[0];
        let header_rule_area = vertical[1];
        let body_area = vertical[2];
        let approval_area = vertical[3];
        let composer_rule_area = vertical[4];
        let composer_area = vertical[5];
        let footer_area = vertical[6];

        metrics.composer_area = composer_area;
        render_header(frame, header_area, state, &mut metrics.hit_map);
        render_hairline(frame, header_rule_area, border_color());
        render_body(frame, body_area, state, metrics);

        if approval_height > 0
            && let Some(card) = state.overlay.pending_permissions.first()
        {
            let approval_actor = card
                .origin
                .as_deref()
                .and_then(|origin| {
                    state
                        .streaming
                        .workers
                        .values()
                        .find(|w| {
                            origin == w.name
                                || origin == w.session_id
                                || origin.ends_with(&format!(" · {}", w.name))
                        })
                        .or_else(|| {
                            state
                                .streaming
                                .workers
                                .values()
                                .find(|w| origin.contains(&w.session_id))
                        })
                })
                .map(|w| crate::tui_app::worker_display::worker_actor_label(w, state))
                .filter(|label| !label.is_empty())
                .or_else(|| crate::tui_app::worker_display::active_actor_label(state));
            render_approval_card(
                frame,
                approval_area,
                card,
                approval_actor.as_deref(),
                ApprovalRenderState {
                    selected: state.overlay.approval_selected,
                    in_grace: state.approval_in_grace(),
                    scroll: state.overlay.approval_scroll,
                    scrollbar_dragging: state.viewport.active_scrollbar_drag
                        == Some(ScrollZone::Approval),
                },
                &mut metrics.hit_map,
            );
        }

        let rule_color =
            if state.session.active_turn.is_some() || state.notifications.pending_op.is_some() {
                accent_color()
            } else if state.overlay.overlay.is_none() {
                border_focus_color()
            } else {
                border_color()
            };
        render_hairline(frame, composer_rule_area, rule_color);
        let max_scroll = metrics
            .total_lines
            .saturating_sub(metrics.transcript_area.height as usize);
        let visible_scroll = state.transcript_unread_lines(metrics).min(max_scroll);
        if visible_scroll > 0 {
            let jump = t!(app::SCROLL_NEW, count = visible_scroll).into_owned();
            let jump_w = jump.width() as u16;
            if composer_rule_area.width > jump_w + 2 {
                let x = composer_rule_area.x + composer_rule_area.width - jump_w - 1;
                metrics.hit_map.push_target(
                    Rect::new(x, composer_rule_area.y, jump_w, 1),
                    HitTarget::StatusScrollBottom,
                );
                frame.render_widget(
                    Paragraph::new(Span::styled(
                        jump,
                        accent_style().add_modifier(Modifier::BOLD),
                    )),
                    Rect::new(x, composer_rule_area.y, jump_w, 1),
                );
            }
        }

        let placeholder = if state.session.harness.is_empty() {
            t!(app::PLACEHOLDER_CONNECT)
        } else if !state.session.session_connected {
            t!(app::PLACEHOLDER_START)
        } else if state.session.active_turn.is_some() {
            t!(app::PLACEHOLDER_QUEUE)
        } else {
            t!(app::PLACEHOLDER_DEFAULT)
        };
        let composer_focused = state.overlay.overlay.is_none();
        let rendered = if composer_area.height > 0 && composer_area.width > 0 {
            let rendered = state.composer.editor.render(
                composer_area.width as usize,
                composer_area.height as usize,
                composer_focused,
                placeholder.as_ref(),
            );
            frame.render_widget(Paragraph::new(rendered.lines.clone()), composer_area);
            if composer_focused {
                metrics
                    .hit_map
                    .push_target(composer_area, HitTarget::Composer);
            }
            Some(rendered)
        } else {
            None
        };
        render_status_bar(frame, footer_area, state, &mut metrics.hit_map);

        if state.overlay.overlay.is_none() {
            let matches = visible_slash_matches(
                state.composer.editor.text(),
                &state.session.controls,
                &state.session.harness,
                state.composer.slash_popup_dismissed.as_deref(),
            );
            if !matches.is_empty() {
                render_slash_popup(
                    frame,
                    composer_rule_area,
                    state.composer.editor.text(),
                    &matches,
                    state.composer.slash_selected,
                    &mut metrics.hit_map,
                );
            } else {
                render_file_popup(frame, composer_rule_area, state, &mut metrics.hit_map);
            }
            if let Some(rendered) = rendered
                && (state.overlay.pending_permissions.is_empty()
                    || !state.composer.editor.is_empty())
            {
                let cx = composer_area
                    .x
                    .saturating_add(rendered.cursor_col)
                    .min(composer_area.right().saturating_sub(1));
                let cy = composer_area
                    .y
                    .saturating_add(rendered.cursor_row)
                    .min(composer_area.bottom().saturating_sub(1));
                frame.set_cursor_position((cx, cy));
            }
        }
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
