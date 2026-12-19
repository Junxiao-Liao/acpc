use acpc_protocol::capabilities::{ResearchDepth, format_research_command};
use acpc_protocol::elicitation::FormDecision;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::tui_app::form_input::{handle_form_esc, handle_form_key};
use crate::tui_app::input::UiAction;
use crate::tui_app::model_picker_input::handle_model_picker_key;
use crate::tui_app::overlay_state::{BridgeOverlay, Overlay, SetupStep, session_matches};
use crate::tui_app::render_overlays::HELP_LINE_COUNT;
use crate::tui_app::render_worker_inspector::worker_inspector_line_count;
use crate::tui_app::setup_input::handle_setup_key;
use crate::tui_app::state::{RenderMetrics, TuiState};

pub fn handle_overlay_key(
    state: &mut TuiState,
    key: KeyEvent,
    metrics: &RenderMetrics,
) -> UiAction {
    if matches!(state.overlay, Some(Overlay::Setup(_))) {
        return handle_setup_key(state, key);
    }
    if key.code == KeyCode::Esc {
        if state.cancel_pending_op() {
            return UiAction::None;
        }
        match state.overlay.take() {
            Some(Overlay::ModelPicker(mut picker)) => {
                if !picker.query.is_empty() {
                    picker.query.clear();
                    picker.selected = 0;
                    picker.scroll = 0;
                    state.overlay = Some(Overlay::ModelPicker(picker));
                    return UiAction::None;
                }
                if let Some(setup) = picker.return_to_setup.take() {
                    state.overlay = Some(Overlay::Setup(setup));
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
                    state.overlay = Some(Overlay::Sessions {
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
                    state.overlay = Some(Overlay::Form(form));
                    action
                } else {
                    UiAction::ResolveForm(form.decision_id, FormDecision::Cancel)
                }
            }
            _ => UiAction::None,
        }
    } else {
        let Some(mut overlay) = state.overlay.take() else {
            return UiAction::None;
        };
        let mut keep_overlay = true;
        let action = match &mut overlay {
            Overlay::FirstRun { selected } => match key.code {
                KeyCode::Up => {
                    *selected = selected.saturating_sub(1);
                    UiAction::None
                }
                KeyCode::Down => {
                    *selected = (*selected + 1).min(2);
                    UiAction::None
                }
                KeyCode::Char('c') | KeyCode::Char('C') => {
                    keep_overlay = false;
                    UiAction::OpenQuickCommand
                }
                KeyCode::Char('r') | KeyCode::Char('R') => {
                    keep_overlay = false;
                    UiAction::OpenQuickRegistry
                }
                KeyCode::Char('a') | KeyCode::Char('A') => {
                    keep_overlay = false;
                    UiAction::OpenSetup(SetupStep::Harnesses)
                }
                KeyCode::Enter => {
                    keep_overlay = false;
                    match *selected {
                        0 => UiAction::OpenQuickCommand,
                        1 => UiAction::OpenQuickRegistry,
                        _ => UiAction::OpenSetup(SetupStep::Harnesses),
                    }
                }
                _ => UiAction::None,
            },
            Overlay::Help { scroll } => match key.code {
                KeyCode::Up | KeyCode::Char('k') => {
                    *scroll = scroll.saturating_sub(1);
                    UiAction::None
                }
                KeyCode::Down | KeyCode::Char('j') => {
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
                    let view = usize::from(metrics.screen_area.height.saturating_sub(4)).max(1);
                    *scroll = HELP_LINE_COUNT.saturating_sub(view);
                    UiAction::None
                }
                KeyCode::Enter => {
                    keep_overlay = false;
                    UiAction::None
                }
                _ => UiAction::None,
            },
            Overlay::Login { .. } => {
                if key.code == KeyCode::Enter {
                    keep_overlay = false;
                }
                UiAction::None
            }
            Overlay::ModelPicker(picker) => {
                let result = handle_model_picker_key(picker, key, &mut keep_overlay);
                if !keep_overlay && let Some(setup) = picker.return_to_setup.take() {
                    state.overlay = Some(Overlay::Setup(setup));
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
                KeyCode::Up | KeyCode::Char('k') => {
                    *selected = selected.saturating_sub(1);
                    if *selected < *scroll {
                        *scroll = *selected;
                    }
                    UiAction::None
                }
                KeyCode::Down | KeyCode::Char('j') => {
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
            Overlay::TierPicker {
                command,
                rows,
                selected,
                scroll,
            } => match key.code {
                KeyCode::Up | KeyCode::Char('k') => {
                    *selected = selected.saturating_sub(1);
                    if *selected < *scroll {
                        *scroll = *selected;
                    }
                    UiAction::None
                }
                KeyCode::Down | KeyCode::Char('j') => {
                    if *selected + 1 < rows.len() {
                        *selected += 1;
                    }
                    UiAction::None
                }
                KeyCode::Home => {
                    *selected = 0;
                    *scroll = 0;
                    UiAction::None
                }
                KeyCode::End => {
                    *selected = rows.len().saturating_sub(1);
                    UiAction::None
                }
                KeyCode::Enter => {
                    let Some(row) = rows.get(*selected) else {
                        return UiAction::None;
                    };
                    let tier = row.tier;
                    keep_overlay = false;
                    match command {
                        crate::tui_app::overlay_state::TierCommand::Model { query } => {
                            UiAction::OpenTierModelPicker {
                                tier,
                                query: query.clone(),
                            }
                        }
                        crate::tui_app::overlay_state::TierCommand::Effort { level } => {
                            UiAction::OpenTierEffortPicker {
                                tier,
                                typed: level.clone(),
                            }
                        }
                    }
                }
                _ => UiAction::None,
            },
            Overlay::EffortPicker {
                tier,
                harness_id,
                model_id,
                options,
                selected,
                scroll,
            } => match key.code {
                KeyCode::Up | KeyCode::Char('k') | KeyCode::Left => {
                    *selected = selected.saturating_sub(1);
                    if *selected < *scroll {
                        *scroll = *selected;
                    }
                    UiAction::None
                }
                KeyCode::Down | KeyCode::Char('j') | KeyCode::Right => {
                    if *selected + 1 < options.len() {
                        *selected += 1;
                    }
                    UiAction::None
                }
                KeyCode::Home => {
                    *selected = 0;
                    *scroll = 0;
                    UiAction::None
                }
                KeyCode::End => {
                    *selected = options.len().saturating_sub(1);
                    UiAction::None
                }
                KeyCode::Enter => {
                    let Some(choice) = options.get(*selected) else {
                        return UiAction::None;
                    };
                    keep_overlay = false;
                    UiAction::SetTierEffort {
                        tier: *tier,
                        harness_id: harness_id.clone(),
                        model_id: model_id.clone(),
                        level: choice.value.clone(),
                    }
                }
                _ => UiAction::None,
            },
            Overlay::SwitchHarness {
                harnesses,
                selected,
                scroll,
            } => match key.code {
                KeyCode::Up | KeyCode::Char('k') => {
                    *selected = selected.saturating_sub(1);
                    if *selected < *scroll {
                        *scroll = *selected;
                    }
                    UiAction::None
                }
                KeyCode::Down | KeyCode::Char('j') => {
                    if *selected + 1 < harnesses.len() {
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
                        .min(harnesses.len().saturating_sub(1));
                    UiAction::None
                }
                KeyCode::Home => {
                    *selected = 0;
                    *scroll = 0;
                    UiAction::None
                }
                KeyCode::End => {
                    *selected = harnesses.len().saturating_sub(1);
                    UiAction::None
                }
                KeyCode::Enter => {
                    if let Some(target) = harnesses.get(*selected) {
                        keep_overlay = false;
                        UiAction::SwitchHarness(target.clone())
                    } else {
                        UiAction::None
                    }
                }
                _ => UiAction::None,
            },
            Overlay::Sessions {
                sessions,
                selected,
                scroll,
                query,
            } => {
                let visible = sessions
                    .iter()
                    .filter(|item| session_matches(item, query.value()))
                    .count();
                let control_action = if key.modifiers.contains(KeyModifiers::CONTROL) {
                    match key.code {
                        KeyCode::Char('n') | KeyCode::Char('N') => {
                            keep_overlay = false;
                            Some(UiAction::NewSession)
                        }
                        KeyCode::Char('o') | KeyCode::Char('O') => {
                            let item = sessions
                                .iter()
                                .filter(|item| session_matches(item, query.value()))
                                .nth(*selected);
                            if let Some(item) = item {
                                keep_overlay = false;
                                Some(UiAction::OpenSessionHistory(item.id))
                            } else {
                                Some(UiAction::None)
                            }
                        }
                        _ => None,
                    }
                } else {
                    None
                };
                if let Some(action) = control_action {
                    action
                } else {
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
                            if let Some(item) = sessions
                                .iter()
                                .filter(|item| session_matches(item, query.value()))
                                .nth(*selected)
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
            }
            Overlay::Research {
                depth,
                topic,
                focused,
            } => match key.code {
                KeyCode::Up | KeyCode::BackTab => {
                    *focused = (*focused + 1) % 2;
                    UiAction::None
                }
                KeyCode::Down | KeyCode::Tab => {
                    *focused = (*focused + 1) % 2;
                    UiAction::None
                }
                KeyCode::Left | KeyCode::Right if *focused == 0 => {
                    let forward = key.code == KeyCode::Right;
                    *depth = match (*depth, forward) {
                        (ResearchDepth::Quick, true) => ResearchDepth::Standard,
                        (ResearchDepth::Standard, true) => ResearchDepth::Deep,
                        (ResearchDepth::Deep, true) => ResearchDepth::Quick,
                        (ResearchDepth::Quick, false) => ResearchDepth::Deep,
                        (ResearchDepth::Standard, false) => ResearchDepth::Quick,
                        (ResearchDepth::Deep, false) => ResearchDepth::Standard,
                    };
                    UiAction::None
                }
                KeyCode::Enter => {
                    if *focused == 0 {
                        *focused = 1;
                        UiAction::None
                    } else if !topic.value().trim().is_empty() {
                        keep_overlay = false;
                        UiAction::SubmitPrompt(format_research_command(*depth, topic.value()))
                    } else {
                        UiAction::None
                    }
                }
                _ => {
                    if *focused == 1 {
                        topic.handle_key(key);
                    }
                    UiAction::None
                }
            },
            Overlay::Tree(tree) => {
                crate::tui_app::tree_overlay::handle_tree_key(tree, key, &mut keep_overlay)
            }
            Overlay::WorkerInspector { worker, scroll } => match key.code {
                KeyCode::Up | KeyCode::Char('k') => {
                    *scroll = scroll.saturating_sub(1);
                    UiAction::None
                }
                KeyCode::Down | KeyCode::Char('j') => {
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
            Overlay::Setup(_) => UiAction::None,
        };
        if keep_overlay {
            state.overlay = Some(overlay);
        }
        action
    }
}

fn handle_bridge_key(ov: &mut BridgeOverlay, key: KeyEvent, keep_overlay: &mut bool) -> UiAction {
    match key.code {
        KeyCode::Tab | KeyCode::Down => {
            ov.focused = (ov.focused + 1) % 3;
            UiAction::None
        }
        KeyCode::BackTab | KeyCode::Up => {
            ov.focused = (ov.focused + 2) % 3;
            UiAction::None
        }
        KeyCode::Enter => {
            if ov.focused < 2 {
                ov.focused += 1;
                return UiAction::None;
            }
            if ov.connected {
                *keep_overlay = false;
                return UiAction::DisconnectBridge;
            }
            if ov.origin.value().trim().is_empty() || ov.token.value().trim().is_empty() {
                ov.error = "Host URL and JWT token are required.".to_owned();
                return UiAction::None;
            }
            *keep_overlay = false;
            UiAction::ConnectBridge {
                origin: ov.origin.value().trim().to_owned(),
                token: ov.token.value().trim().to_owned(),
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
