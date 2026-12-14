use acpc_protocol::capabilities::{ResearchDepth, filter_models, format_research_command};
use acpc_protocol::elicitation::FormDecision;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::tui_app::form_state::{FormFieldKind, FormState};
use crate::tui_app::input::UiAction;
use crate::tui_app::overlay_state::{
    BridgeOverlay, ModelPickerState, ModelPickerTarget, Overlay, SetupStep, session_matches,
};
use crate::tui_app::setup_input::{build_fusion_apply, handle_setup_key};
use crate::tui_app::state::TuiState;

pub fn handle_overlay_key(state: &mut TuiState, key: KeyEvent) -> UiAction {
    if matches!(state.overlay, Some(Overlay::Setup(_))) {
        return handle_setup_key(state, key);
    }
    if key.code == KeyCode::Esc {
        if state.cancel_pending_op() {
            return UiAction::None;
        }
        if let Some(Overlay::ModelPicker(mut picker)) = state.overlay.take() {
            if let Some(setup) = picker.return_to_setup.take() {
                state.overlay = Some(Overlay::Setup(setup));
            }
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
        Overlay::FirstRun { selected } => match key.code {
            KeyCode::Up | KeyCode::Left => {
                *selected = selected.saturating_sub(1);
                UiAction::None
            }
            KeyCode::Down | KeyCode::Right | KeyCode::Tab => {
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
            if key.modifiers.contains(KeyModifiers::CONTROL) {
                match key.code {
                    KeyCode::Enter => {
                        if let Some(item) = sessions
                            .iter()
                            .filter(|item| session_matches(item, query.value()))
                            .nth(*selected)
                        {
                            return UiAction::ResumeSession(item.id);
                        }
                        return UiAction::None;
                    }
                    KeyCode::Char('n') | KeyCode::Char('N') => {
                        return UiAction::NewSession;
                    }
                    _ => {}
                }
            }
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
                KeyCode::Enter => {
                    if let Some(item) = sessions
                        .iter()
                        .filter(|item| session_matches(item, query.value()))
                        .nth(*selected)
                    {
                        keep_overlay = false;
                        UiAction::OpenSessionHistory(item.id)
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
                if !topic.value().trim().is_empty() {
                    keep_overlay = false;
                    UiAction::SubmitPrompt(format_research_command(*depth, topic.value()))
                } else {
                    UiAction::None
                }
            }
            _ => {
                topic.handle_key(key);
                UiAction::None
            }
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

pub fn apply_model_picker_choice(
    picker: &mut ModelPickerState,
    chosen_id: String,
    save_as_harness_default: bool,
    keep_overlay: &mut bool,
) -> UiAction {
    *keep_overlay = false;
    match picker.target {
        ModelPickerTarget::ActiveSession => {
            if save_as_harness_default {
                UiAction::SelectModelAndSaveDefault {
                    harness_id: picker.harness_id.clone(),
                    model_id: chosen_id,
                }
            } else {
                UiAction::SelectModel(chosen_id)
            }
        }
        ModelPickerTarget::HarnessDefault { .. } => UiAction::SetHarnessDefaultModel {
            id: picker.harness_id.clone(),
            model_id: Some(chosen_id),
        },
        ModelPickerTarget::SetupTierLead => {
            if let Some(setup) = picker.return_to_setup.as_mut() {
                setup.lead_model = chosen_id;
                return UiAction::ApplyFusion(build_fusion_apply(setup, true));
            }
            UiAction::None
        }
        ModelPickerTarget::SetupTierMiddle => {
            if let Some(setup) = picker.return_to_setup.as_mut() {
                setup.middle_model = chosen_id;
                return UiAction::ApplyFusion(build_fusion_apply(setup, true));
            }
            UiAction::None
        }
        ModelPickerTarget::SetupTierWorker => {
            if let Some(setup) = picker.return_to_setup.as_mut() {
                setup.worker_model = chosen_id;
                return UiAction::ApplyFusion(build_fusion_apply(setup, true));
            }
            UiAction::None
        }
        ModelPickerTarget::FormDefaultModel => {
            if let Some(setup) = picker.return_to_setup.as_mut()
                && let Some(form) = setup.form.as_mut()
            {
                form.default_model.set_value(chosen_id);
            }
            UiAction::None
        }
    }
}

pub fn handle_model_picker_key(
    picker: &mut ModelPickerState,
    key: KeyEvent,
    keep_overlay: &mut bool,
) -> UiAction {
    if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('t') {
        return UiAction::ProbeActiveHarnessForPicker(picker.harness_id.clone());
    }
    if key.modifiers.contains(KeyModifiers::CONTROL)
        && key.code == KeyCode::Char('d')
        && picker.allow_save_default
    {
        if let Some(chosen) = resolve_picker_selection(picker) {
            return apply_model_picker_choice(picker, chosen, true, keep_overlay);
        }
        return UiAction::None;
    }
    let result = filter_models(
        &picker.models,
        picker.current_model.as_deref(),
        picker.query.value(),
    );
    match key.code {
        KeyCode::Up => {
            picker.selected = picker.selected.saturating_sub(1);
            if picker.selected < picker.scroll {
                picker.scroll = picker.selected;
            }
            UiAction::None
        }
        KeyCode::Down => {
            if picker.selected + 1 < result.matches.len() {
                picker.selected += 1;
            }
            UiAction::None
        }
        KeyCode::Enter => {
            if let Some(chosen) = resolve_picker_selection(picker) {
                return apply_model_picker_choice(picker, chosen, false, keep_overlay);
            }
            UiAction::None
        }
        _ => {
            if picker.query.handle_key(key) {
                picker.selected = 0;
                picker.scroll = 0;
            }
            UiAction::None
        }
    }
}

pub fn resolve_picker_selection(picker: &ModelPickerState) -> Option<String> {
    let result = filter_models(
        &picker.models,
        picker.current_model.as_deref(),
        picker.query.value(),
    );
    if let Some(chosen) = result.matches.get(picker.selected) {
        return Some(chosen.id.clone());
    }
    let custom = picker.query.value().trim();
    (!custom.is_empty()).then(|| custom.to_owned())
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
