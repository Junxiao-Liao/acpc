use acpc_protocol::capabilities::{ResearchDepth, format_research_command};
use acpc_protocol::elicitation::FormDecision;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::tui_app::form_state::{FormFieldKind, FormState};
use crate::tui_app::fusion_overlay::{FusionKeyResult, handle_fusion_key};
use crate::tui_app::harnesses_overlay::handle_harnesses_key;
use crate::tui_app::input::UiAction;
use crate::tui_app::overlay_state::{BridgeOverlay, Overlay};
use crate::tui_app::state::TuiState;

pub fn handle_overlay_key(state: &mut TuiState, key: KeyEvent) -> UiAction {
    if key.code == KeyCode::Esc {
        if let Some(Overlay::Harnesses(mut ov)) = state.overlay.take() {
            if ov.pending_consent.take().is_some() {
                state.overlay = Some(Overlay::Harnesses(ov));
                return UiAction::None;
            }
            if ov.filtering {
                ov.filtering = false;
                state.overlay = Some(Overlay::Harnesses(ov));
                return UiAction::None;
            }
            if !ov.filter.is_empty() {
                ov.filter.clear();
                state.overlay = Some(Overlay::Harnesses(ov));
                return UiAction::None;
            }
            if ov.form.take().is_some() {
                state.overlay = Some(Overlay::Harnesses(ov));
                return UiAction::None;
            }
            if ov.first_run && ov.configured.is_empty() {
                state.overlay = Some(Overlay::Harnesses(ov));
                return UiAction::Quit;
            }
            return UiAction::None;
        }
        if let Some(Overlay::Fusion(mut ov)) = state.overlay.take()
            && ov.saving_profile_name.take().is_some()
        {
            state.overlay = Some(Overlay::Fusion(ov));
            return UiAction::None;
        }
        if let Some(Overlay::ModelSearch {
            return_to_fusion: Some(fusion),
            ..
        }) = state.overlay.take()
        {
            state.overlay = Some(Overlay::Fusion(*fusion));
            return UiAction::None;
        }
        if let Some(Overlay::Form(form)) = state.overlay.take() {
            return UiAction::ResolveForm(form.decision_id, FormDecision::Cancel);
        }
        state.overlay = None;
        return UiAction::None;
    }

    let Some(mut overlay) = state.overlay.take() else {
        return UiAction::None;
    };
    let mut keep_overlay = true;
    let action = match &mut overlay {
        Overlay::Help | Overlay::Login { .. } => {
            if key.code == KeyCode::Enter {
                keep_overlay = false;
            }
            UiAction::None
        }
        Overlay::Harnesses(ov) => handle_harnesses_key(ov, key, &mut keep_overlay),
        Overlay::Fusion(ov) => match handle_fusion_key(ov, state, key, &mut keep_overlay) {
            FusionKeyResult::OpenModelSearch => {
                let boxed = Box::new(ov.clone());
                state.overlay = Some(Overlay::ModelSearch {
                    query: String::new(),
                    selected: 0,
                    return_to_fusion: Some(boxed),
                });
                return UiAction::None;
            }
            FusionKeyResult::Action(action) => action,
        },
        Overlay::ModelSearch {
            query,
            selected,
            return_to_fusion,
        } => match key.code {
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
                    if let Some(mut fusion) = return_to_fusion.take() {
                        fusion.lead_model = chosen.id.clone();
                        state.overlay = Some(Overlay::Fusion(*fusion));
                        return UiAction::None;
                    }
                    keep_overlay = false;
                    UiAction::SelectModel(chosen.id.clone())
                } else {
                    UiAction::None
                }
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
                    keep_overlay = false;
                    UiAction::SwitchHarness(target.clone())
                } else {
                    UiAction::None
                }
            }
            _ => UiAction::None,
        },
        Overlay::Sessions { sessions, selected } => match key.code {
            KeyCode::Up => {
                *selected = selected.saturating_sub(1);
                UiAction::None
            }
            KeyCode::Down => {
                if *selected + 1 < sessions.len() {
                    *selected += 1;
                }
                UiAction::None
            }
            KeyCode::Char('n') => {
                keep_overlay = false;
                UiAction::NewSession
            }
            KeyCode::Enter => {
                if let Some(item) = sessions.get(*selected) {
                    keep_overlay = false;
                    UiAction::ResumeSession(item.id)
                } else {
                    UiAction::None
                }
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
                    keep_overlay = false;
                    UiAction::SubmitPrompt(format_research_command(*depth, topic))
                } else {
                    UiAction::None
                }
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
        Overlay::Bridge(ov) => handle_bridge_key(ov, key, &mut keep_overlay),
        Overlay::Form(form) => handle_form_key(form, state, key, &mut keep_overlay),
    };
    if keep_overlay {
        state.overlay = Some(overlay);
    }
    action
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
            if ov.origin.trim().is_empty() || ov.token.trim().is_empty() {
                ov.error = "Host URL and JWT token are required.".to_owned();
                return UiAction::None;
            }
            *keep_overlay = false;
            UiAction::ConnectBridge {
                origin: ov.origin.trim().to_owned(),
                token: ov.token.trim().to_owned(),
            }
        }
        KeyCode::Backspace => {
            match ov.focused {
                0 => {
                    ov.origin.pop();
                }
                1 => {
                    ov.token.pop();
                }
                _ => {}
            }
            UiAction::None
        }
        KeyCode::Char(ch) => {
            match ov.focused {
                0 => ov.origin.push(ch),
                1 => ov.token.push(ch),
                _ => {}
            }
            UiAction::None
        }
        _ => UiAction::None,
    }
}

fn handle_form_key(
    form: &mut FormState,
    state: &mut TuiState,
    key: KeyEvent,
    keep_overlay: &mut bool,
) -> UiAction {
    if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('d') {
        *keep_overlay = false;
        return UiAction::ResolveForm(form.decision_id, FormDecision::Decline);
    }
    if form.use_raw_json {
        return match key.code {
            KeyCode::Enter => match form.build_answer() {
                Ok(content) => {
                    *keep_overlay = false;
                    UiAction::ResolveForm(form.decision_id, FormDecision::Accept { content })
                }
                Err(message) => {
                    state.notice = message;
                    UiAction::None
                }
            },
            KeyCode::Backspace => {
                form.raw_json.pop();
                UiAction::None
            }
            KeyCode::Char(ch) => {
                form.raw_json.push(ch);
                UiAction::None
            }
            _ => UiAction::None,
        };
    }

    let len = form.fields.len();
    match key.code {
        KeyCode::Up | KeyCode::BackTab => {
            form.selected = (form.selected + len - 1) % len;
            UiAction::None
        }
        KeyCode::Down | KeyCode::Tab => {
            form.selected = (form.selected + 1) % len;
            UiAction::None
        }
        KeyCode::Left => {
            if let Some(field) = form.fields.get_mut(form.selected) {
                match &mut field.kind {
                    FormFieldKind::Boolean(b) => *b = !*b,
                    FormFieldKind::Enum { options, selected } if !options.is_empty() => {
                        *selected = (*selected + options.len() - 1) % options.len();
                    }
                    _ => {}
                }
            }
            UiAction::None
        }
        KeyCode::Right => {
            if let Some(field) = form.fields.get_mut(form.selected) {
                match &mut field.kind {
                    FormFieldKind::Boolean(b) => *b = !*b,
                    FormFieldKind::Enum { options, selected } if !options.is_empty() => {
                        *selected = (*selected + 1) % options.len();
                    }
                    _ => {}
                }
            }
            UiAction::None
        }
        KeyCode::Char(' ') => {
            if let Some(field) = form.fields.get_mut(form.selected) {
                match &mut field.kind {
                    FormFieldKind::Boolean(b) => *b = !*b,
                    FormFieldKind::Text(text) => text.push(' '),
                    _ => {}
                }
            }
            UiAction::None
        }
        KeyCode::Enter => match form.build_answer() {
            Ok(content) => {
                *keep_overlay = false;
                UiAction::ResolveForm(form.decision_id, FormDecision::Accept { content })
            }
            Err(message) => {
                state.notice = message;
                UiAction::None
            }
        },
        KeyCode::Backspace => {
            if let Some(field) = form.fields.get_mut(form.selected) {
                match &mut field.kind {
                    FormFieldKind::Text(text) | FormFieldKind::Number { text, .. } => {
                        text.pop();
                    }
                    _ => {}
                }
            }
            UiAction::None
        }
        KeyCode::Char(ch) => {
            if let Some(field) = form.fields.get_mut(form.selected) {
                match &mut field.kind {
                    FormFieldKind::Text(text) => text.push(ch),
                    FormFieldKind::Number { text, .. }
                        if ch.is_ascii_digit() || matches!(ch, '.' | '-') =>
                    {
                        text.push(ch);
                    }
                    _ => {}
                }
            }
            UiAction::None
        }
        _ => UiAction::None,
    }
}
