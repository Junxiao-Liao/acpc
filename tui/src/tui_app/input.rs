use acpc_protocol::approvals::PermissionDecision;
use acpc_protocol::capabilities::{ResearchDepth, format_research_command};
use acpc_protocol::elicitation::FormDecision;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use serde_json::{Map, Value};
use uuid::Uuid;

use crate::tui_app::state::{Overlay, TuiState};

pub enum UiAction {
    None,
    SubmitPrompt(String),
    CancelTurn,
    ResolvePermission(Uuid, PermissionDecision),
    ResolveForm(Uuid, FormDecision),
    OpenSwitchOverlay,
    SwitchHarness(String),
    SelectModel(String),
    StartLogin,
    Quit,
}

pub fn handle_key(state: &mut TuiState, key: KeyEvent) -> UiAction {
    if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
        return UiAction::Quit;
    }
    if state.overlay.is_some() {
        return handle_overlay_key(state, key);
    }
    if key.modifiers.contains(KeyModifiers::ALT)
        && let Some(card) = state.pending_permissions.first()
    {
        let decision = match key.code {
            KeyCode::Char('a') => Some(PermissionDecision::Approve),
            KeyCode::Char('d') => Some(PermissionDecision::Deny),
            KeyCode::Char('s') => Some(PermissionDecision::AlwaysThisSession),
            KeyCode::Char('c') => Some(PermissionDecision::Cancel),
            _ => None,
        };
        if let Some(decision) = decision {
            return UiAction::ResolvePermission(card.decision_id, decision);
        }
    }
    if key.modifiers.contains(KeyModifiers::CONTROL) {
        return match key.code {
            KeyCode::Char('h') => {
                state.overlay = Some(Overlay::Help);
                UiAction::None
            }
            KeyCode::Char('k') => {
                state.overlay = Some(Overlay::ModelSearch {
                    query: String::new(),
                    selected: 0,
                });
                UiAction::None
            }
            KeyCode::Char('s') => UiAction::OpenSwitchOverlay,
            KeyCode::Char('w') => {
                state.show_workers_pane = !state.show_workers_pane;
                UiAction::None
            }
            KeyCode::Char('x') => UiAction::CancelTurn,
            KeyCode::Char('f') => {
                if let Some(form) = state.pending_forms.first() {
                    state.overlay = Some(Overlay::Form {
                        decision_id: form.decision_id,
                        message: form.message.clone(),
                        json_input: "{}".to_owned(),
                    });
                }
                UiAction::None
            }
            _ => UiAction::None,
        };
    }
    match key.code {
        KeyCode::PageUp => {
            state.scroll_from_bottom = state.scroll_from_bottom.saturating_add(6);
            UiAction::None
        }
        KeyCode::PageDown => {
            state.scroll_from_bottom = state.scroll_from_bottom.saturating_sub(6);
            UiAction::None
        }
        KeyCode::Up => {
            if !state.history.is_empty() {
                let next = match state.history_index {
                    None => state.history.len() - 1,
                    Some(index) => index.saturating_sub(1),
                };
                state.history_index = Some(next);
                state.composer = state.history[next].clone();
            }
            UiAction::None
        }
        KeyCode::Down => {
            if let Some(index) = state.history_index {
                if index + 1 < state.history.len() {
                    state.history_index = Some(index + 1);
                    state.composer = state.history[index + 1].clone();
                } else {
                    state.history_index = None;
                    state.composer.clear();
                }
            }
            UiAction::None
        }
        KeyCode::Enter => {
            if key.modifiers.contains(KeyModifiers::SHIFT)
                || key.modifiers.contains(KeyModifiers::ALT)
            {
                state.composer.push('\n');
                return UiAction::None;
            }
            let text = state.composer.trim().to_owned();
            state.composer.clear();
            state.history_index = None;
            if text.is_empty() {
                return UiAction::None;
            }
            if state.history.last().map(String::as_str) != Some(text.as_str()) {
                state.history.push(text.clone());
                if state.history.len() > 100 {
                    state.history.remove(0);
                }
            }
            dispatch_composer_line(state, &text)
        }
        KeyCode::Backspace => {
            state.composer.pop();
            UiAction::None
        }
        KeyCode::Char(ch) => {
            state.composer.push(ch);
            UiAction::None
        }
        _ => UiAction::None,
    }
}

fn dispatch_composer_line(state: &mut TuiState, text: &str) -> UiAction {
    if text == "/quit" {
        return UiAction::Quit;
    }
    if text == "/help" {
        state.overlay = Some(Overlay::Help);
        return UiAction::None;
    }
    if text == "/cancel-turn" {
        return UiAction::CancelTurn;
    }
    if text == "/login" {
        return UiAction::StartLogin;
    }
    if text == "/switch" {
        return UiAction::OpenSwitchOverlay;
    }
    if let Some(target) = text.strip_prefix("/switch ") {
        let target = target.trim();
        if !target.is_empty() {
            return UiAction::SwitchHarness(target.to_owned());
        }
        return UiAction::OpenSwitchOverlay;
    }
    if text == "/model" {
        state.overlay = Some(Overlay::ModelSearch {
            query: String::new(),
            selected: 0,
        });
        return UiAction::None;
    }
    if let Some(query) = text.strip_prefix("/model ") {
        let query = query.trim();
        if state.controls.models.iter().any(|model| model.id == query) {
            return UiAction::SelectModel(query.to_owned());
        }
        state.overlay = Some(Overlay::ModelSearch {
            query: query.to_owned(),
            selected: 0,
        });
        return UiAction::None;
    }
    if text == "/research" {
        state.overlay = Some(Overlay::Research {
            depth: ResearchDepth::Standard,
            topic: String::new(),
        });
        return UiAction::None;
    }
    if let Some(rest) = text.strip_prefix("/research ") {
        let mut parts = rest.trim().splitn(2, ' ');
        if let (Some(first), Some(second)) = (parts.next(), parts.next())
            && let Some(depth) = ResearchDepth::parse(first)
            && !second.trim().is_empty()
        {
            return UiAction::SubmitPrompt(format_research_command(depth, second));
        }
        state.overlay = Some(Overlay::Research {
            depth: ResearchDepth::Standard,
            topic: rest.trim().to_owned(),
        });
        return UiAction::None;
    }
    if let Some(card) = state.pending_permissions.first() {
        let decision = match text {
            "/approve" => Some(PermissionDecision::Approve),
            "/deny" => Some(PermissionDecision::Deny),
            "/always-this-session" => Some(PermissionDecision::AlwaysThisSession),
            "/cancel" => Some(PermissionDecision::Cancel),
            _ => None,
        };
        if let Some(decision) = decision {
            return UiAction::ResolvePermission(card.decision_id, decision);
        }
    }
    UiAction::SubmitPrompt(text.to_owned())
}

fn handle_overlay_key(state: &mut TuiState, key: KeyEvent) -> UiAction {
    if key.code == KeyCode::Esc {
        if let Some(Overlay::Form { decision_id, .. }) = state.overlay.take() {
            return UiAction::ResolveForm(decision_id, FormDecision::Cancel);
        }
        state.overlay = None;
        return UiAction::None;
    }
    let Some(mut overlay) = state.overlay.take() else {
        return UiAction::None;
    };
    let action = match &mut overlay {
        Overlay::Help | Overlay::Login { .. } => {
            if key.code == KeyCode::Enter {
                return UiAction::None;
            }
            UiAction::None
        }
        Overlay::ModelSearch { query, selected } => match key.code {
            KeyCode::Up => {
                *selected = selected.saturating_sub(1);
                UiAction::None
            }
            KeyCode::Down => {
                let count = state.controls.search_models(query).matches.len();
                if *selected + 1 < count {
                    *selected += 1;
                }
                UiAction::None
            }
            KeyCode::Enter => {
                let matches = state.controls.search_models(query).matches;
                if let Some(chosen) = matches.get(*selected) {
                    return UiAction::SelectModel(chosen.id.clone());
                }
                UiAction::None
            }
            KeyCode::Backspace => {
                query.pop();
                *selected = 0;
                UiAction::None
            }
            KeyCode::Char(ch) => {
                query.push(ch);
                *selected = 0;
                UiAction::None
            }
            _ => UiAction::None,
        },
        Overlay::SwitchHarness {
            harnesses,
            selected,
        } => match key.code {
            KeyCode::Up => {
                *selected = selected.saturating_sub(1);
                UiAction::None
            }
            KeyCode::Down => {
                if *selected + 1 < harnesses.len() {
                    *selected += 1;
                }
                UiAction::None
            }
            KeyCode::Enter => {
                if let Some(target) = harnesses.get(*selected) {
                    return UiAction::SwitchHarness(target.clone());
                }
                UiAction::None
            }
            _ => UiAction::None,
        },
        Overlay::Research { depth, topic } => match key.code {
            KeyCode::Tab => {
                *depth = match depth {
                    ResearchDepth::Quick => ResearchDepth::Standard,
                    ResearchDepth::Standard => ResearchDepth::Deep,
                    ResearchDepth::Deep => ResearchDepth::Quick,
                };
                UiAction::None
            }
            KeyCode::Enter => {
                if !topic.trim().is_empty() {
                    return UiAction::SubmitPrompt(format_research_command(*depth, topic));
                }
                UiAction::None
            }
            KeyCode::Backspace => {
                topic.pop();
                UiAction::None
            }
            KeyCode::Char(ch) => {
                topic.push(ch);
                UiAction::None
            }
            _ => UiAction::None,
        },
        Overlay::Form {
            decision_id,
            json_input,
            ..
        } => {
            if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('d') {
                return UiAction::ResolveForm(*decision_id, FormDecision::Decline);
            }
            match key.code {
                KeyCode::Enter => match serde_json::from_str::<Map<String, Value>>(json_input) {
                    Ok(content) => {
                        return UiAction::ResolveForm(
                            *decision_id,
                            FormDecision::Accept { content },
                        );
                    }
                    Err(_) => {
                        state.notice = "Form answer must be a valid JSON object.".to_owned();
                        UiAction::None
                    }
                },
                KeyCode::Backspace => {
                    json_input.pop();
                    UiAction::None
                }
                KeyCode::Char(ch) => {
                    json_input.push(ch);
                    UiAction::None
                }
                _ => UiAction::None,
            }
        }
    };
    state.overlay = Some(overlay);
    action
}
