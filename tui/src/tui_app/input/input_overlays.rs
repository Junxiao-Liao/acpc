use acpc_protocol::elicitation::FormDecision;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use rust_i18n::t;

use crate::strings::bridge;
use crate::tui_app::form_input::{handle_form_esc, handle_form_key};
use crate::tui_app::form_state::FormLayout;
use crate::tui_app::input::UiAction;
use crate::tui_app::model_picker_input::handle_model_picker_key;
use crate::tui_app::overlay_state::{BridgeOverlay, Overlay, session_matches};
use crate::tui_app::render_worker_inspector::worker_inspector_line_count;
use crate::tui_app::state::{RenderMetrics, TuiState};
use crate::tui_app::ui_chrome::ScrollZone;

pub fn handle_overlay_key(
    state: &mut TuiState,
    key: KeyEvent,
    metrics: &RenderMetrics,
) -> UiAction {
    if matches!(state.overlay.overlay, Some(Overlay::Tiers(_))) {
        return crate::tui_app::tiers_input::handle_tiers_key(state, key);
    }
    if matches!(state.overlay.overlay, Some(Overlay::Connect(_))) {
        return crate::tui_app::connect_input::handle_connect_key(state, key);
    }
    if matches!(key.code, KeyCode::PageUp | KeyCode::PageDown)
        && let Some(Overlay::Form(form)) = state.overlay.overlay.as_mut()
        && let FormLayout::Questions(qform) = &mut form.layout
    {
        let (max_scroll, viewport, current) = metrics
            .hit_map
            .scrollbar_for_zone(ScrollZone::Form)
            .map(|scrollbar| {
                (
                    scrollbar.max_offset,
                    scrollbar.viewport_items,
                    scrollbar.offset,
                )
            })
            .unwrap_or((0, 1, qform.scroll));
        let page = viewport.saturating_sub(1).max(1);
        qform.scroll = if key.code == KeyCode::PageUp {
            current.saturating_sub(page)
        } else {
            current.saturating_add(page).min(max_scroll)
        };
        qform.follow_focus = false;
        return UiAction::None;
    }
    if key.code == KeyCode::Esc {
        if state.cancel_pending_op() {
            return UiAction::None;
        }
        match state.overlay.overlay.take() {
            Some(Overlay::ModelPicker(mut picker)) => {
                if !picker.query.is_empty() {
                    picker.query.clear();
                    picker.selected = 0;
                    picker.scroll = 0;
                    state.overlay.overlay = Some(Overlay::ModelPicker(picker));
                    return UiAction::None;
                }
                if let Some(return_overlay) = picker.return_overlay.take() {
                    state.overlay.overlay = Some(*return_overlay);
                }
                UiAction::None
            }
            Some(Overlay::Sessions {
                sessions,
                selected: _,
                scroll: _,
                mut query,
            }) => {
                if !query.is_empty() {
                    query.clear();
                    state.overlay.overlay = Some(Overlay::Sessions {
                        sessions,
                        selected: 0,
                        scroll: 0,
                        query,
                    });
                }
                UiAction::None
            }
            Some(Overlay::Form(mut form)) => {
                if let Some(action) = handle_form_esc(&mut form) {
                    state.overlay.overlay = Some(Overlay::Form(form));
                    action
                } else {
                    UiAction::ResolveForm(form.decision_id, FormDecision::Cancel)
                }
            }
            Some(Overlay::WorkerInspector { .. }) => {
                state.focus_workers_list();
                UiAction::None
            }
            _ => UiAction::None,
        }
    } else {
        let Some(mut overlay) = state.overlay.overlay.take() else {
            return UiAction::None;
        };
        let mut keep_overlay = true;
        let action = match &mut overlay {
            Overlay::Help { scroll } => match key.code {
                KeyCode::Up => {
                    *scroll = scroll.saturating_sub(1);
                    UiAction::None
                }
                KeyCode::Down => {
                    *scroll = scroll.saturating_add(1);
                    UiAction::None
                }
                KeyCode::PageUp => {
                    *scroll = scroll.saturating_sub(8);
                    UiAction::None
                }
                KeyCode::PageDown => {
                    *scroll = scroll.saturating_add(8);
                    UiAction::None
                }
                KeyCode::Home => {
                    *scroll = 0;
                    UiAction::None
                }
                KeyCode::End => {
                    let total = crate::tui_app::render_overlays::help_lines().len();
                    let view = usize::from(metrics.screen_area.height.saturating_sub(4)).max(1);
                    *scroll = total.saturating_sub(view);
                    UiAction::None
                }
                KeyCode::Enter => {
                    keep_overlay = false;
                    UiAction::None
                }
                _ => UiAction::None,
            },
            Overlay::ModelPicker(picker) => {
                let result = handle_model_picker_key(picker, key, &mut keep_overlay);
                if !keep_overlay && let Some(return_overlay) = picker.return_overlay.take() {
                    state.overlay.overlay = Some(*return_overlay);
                    return result;
                }
                result
            }
            Overlay::ModePicker {
                modes,
                selected,
                scroll,
                ..
            } => match key.code {
                KeyCode::Up => {
                    *selected = selected.saturating_sub(1);
                    if *selected < *scroll {
                        *scroll = *selected;
                    }
                    UiAction::None
                }
                KeyCode::Down => {
                    if *selected + 1 < modes.len() {
                        *selected += 1;
                    }
                    UiAction::None
                }
                KeyCode::PageUp => {
                    *selected = selected.saturating_sub(8);
                    *scroll = (*scroll).min(*selected);
                    UiAction::None
                }
                KeyCode::PageDown => {
                    *selected = selected
                        .saturating_add(8)
                        .min(modes.len().saturating_sub(1));
                    UiAction::None
                }
                KeyCode::Home => {
                    *selected = 0;
                    *scroll = 0;
                    UiAction::None
                }
                KeyCode::End => {
                    *selected = modes.len().saturating_sub(1);
                    UiAction::None
                }
                KeyCode::BackTab => {
                    keep_overlay = false;
                    UiAction::CycleMode
                }
                KeyCode::Tab if key.modifiers.contains(KeyModifiers::SHIFT) => {
                    keep_overlay = false;
                    UiAction::CycleMode
                }
                KeyCode::Enter => {
                    if let Some(choice) = modes.get(*selected) {
                        keep_overlay = false;
                        UiAction::SetMode(choice.value.clone())
                    } else {
                        UiAction::None
                    }
                }
                _ => UiAction::None,
            },
            Overlay::Connect(_) => UiAction::None,
            Overlay::Sessions {
                sessions,
                selected,
                scroll,
                query,
            } => {
                let visible = sessions
                    .iter()
                    .filter(|item| session_matches(item, query.value()))
                    .count()
                    + 1;
                match key.code {
                    KeyCode::Up => {
                        *selected = selected.saturating_sub(1);
                        if *selected < *scroll {
                            *scroll = *selected;
                        }
                        UiAction::None
                    }
                    KeyCode::Down => {
                        if *selected + 1 < visible {
                            *selected += 1;
                        }
                        UiAction::None
                    }
                    KeyCode::PageUp => {
                        *selected = selected.saturating_sub(8);
                        *scroll = (*scroll).min(*selected);
                        UiAction::None
                    }
                    KeyCode::PageDown => {
                        *selected = selected.saturating_add(8).min(visible.saturating_sub(1));
                        UiAction::None
                    }
                    KeyCode::Home => {
                        *selected = 0;
                        *scroll = 0;
                        UiAction::None
                    }
                    KeyCode::End => {
                        *selected = visible.saturating_sub(1);
                        UiAction::None
                    }
                    KeyCode::Enter => {
                        if *selected == 0 {
                            keep_overlay = false;
                            UiAction::NewSession
                        } else if let Some(item) = sessions
                            .iter()
                            .filter(|item| session_matches(item, query.value()))
                            .nth(*selected - 1)
                        {
                            keep_overlay = false;
                            UiAction::ResumeSession(item.id)
                        } else {
                            UiAction::None
                        }
                    }
                    _ => {
                        if query.handle_key(key) {
                            *selected = 0;
                            *scroll = 0;
                        }
                        UiAction::None
                    }
                }
            }
            Overlay::Tree(tree) => {
                crate::tui_app::tree_overlay::handle_tree_key(tree, key, &mut keep_overlay)
            }
            Overlay::WorkerInspector { worker, scroll } => match key.code {
                KeyCode::Up => {
                    *scroll = scroll.saturating_sub(1);
                    UiAction::None
                }
                KeyCode::Down => {
                    *scroll = scroll.saturating_add(1);
                    UiAction::None
                }
                KeyCode::PageUp => {
                    *scroll = scroll.saturating_sub(8);
                    UiAction::None
                }
                KeyCode::PageDown => {
                    *scroll = scroll.saturating_add(8);
                    UiAction::None
                }
                KeyCode::Home => {
                    *scroll = 0;
                    UiAction::None
                }
                KeyCode::End => {
                    let width = usize::from(metrics.screen_area.width).max(24);
                    let view = usize::from(metrics.screen_area.height.saturating_sub(4)).max(1);
                    *scroll =
                        worker_inspector_line_count(state, worker, width).saturating_sub(view);
                    UiAction::None
                }
                _ => UiAction::None,
            },
            Overlay::Bridge(ov) => handle_bridge_key(ov, key, &mut keep_overlay),
            Overlay::Form(form) => handle_form_key(form, state, key, &mut keep_overlay),
            Overlay::Tiers(_) => UiAction::None,
        };
        if keep_overlay {
            state.overlay.overlay = Some(overlay);
        }
        action
    }
}

fn handle_bridge_key(ov: &mut BridgeOverlay, key: KeyEvent, keep_overlay: &mut bool) -> UiAction {
    let slots = ov.slot_count();
    match key.code {
        KeyCode::Down => {
            ov.focused = (ov.focused + 1) % slots;
            UiAction::None
        }
        KeyCode::Up => {
            ov.focused = (ov.focused + slots - 1) % slots;
            UiAction::None
        }
        KeyCode::Left | KeyCode::Right
            if ov.focused >= 2
                && !key
                    .modifiers
                    .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
        {
            ov.focused = if key.code == KeyCode::Left || slots == 3 {
                2
            } else {
                3
            };
            UiAction::None
        }
        KeyCode::Enter => {
            if ov.focused < 2 {
                ov.focused += 1;
                return UiAction::None;
            }
            if ov.focused == 3 {
                *keep_overlay = false;
                return if ov.enabled {
                    UiAction::DisableBridge
                } else {
                    UiAction::ClearBridge
                };
            }
            if !ov.inputs_valid() {
                ov.error = t!(bridge::INPUTS_REQUIRED).into_owned();
                return UiAction::None;
            }
            *keep_overlay = false;
            UiAction::EnableBridge {
                origin: ov.origin.value().trim().to_owned(),
                token: ov.resolved_token(),
            }
        }
        _ => {
            match ov.focused {
                0 => {
                    ov.origin.handle_key(key);
                }
                1 => {
                    ov.token.handle_key(key);
                }
                _ => {}
            }
            UiAction::None
        }
    }
}
