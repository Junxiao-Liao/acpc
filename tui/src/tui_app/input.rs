use std::time::{Duration, Instant};

use acpc_core::{Harness, LayeringPolicy, TierMode};
use acpc_protocol::approvals::PermissionDecision;
use acpc_protocol::capabilities::{ResearchDepth, SessionModel, format_research_command};
use acpc_protocol::elicitation::FormDecision;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use uuid::Uuid;

use crate::tui_app::clipboard::copy_text;
use crate::tui_app::commands::match_slash_commands;
use crate::tui_app::input_overlays::handle_overlay_key;
use crate::tui_app::overlay_state::{BridgeOverlay, HarnessFormSlot, Overlay, SetupStep};
use crate::tui_app::render::approval_choices;
use crate::tui_app::selection::{extract_markdown, extract_screen_text};
use crate::tui_app::state::{RenderMetrics, ToastKind, TuiState};
use crate::tui_app::text_input::TextInput;

pub struct FusionApply {
    pub tier_mode: TierMode,
    pub lead_harness: String,
    pub lead_model: Option<String>,
    pub middle_harness: Option<String>,
    pub middle_model: Option<String>,
    pub worker_harness: Option<String>,
    pub worker_model: Option<String>,
    pub layering_policy: LayeringPolicy,
    pub allow_automated_workers: bool,
    pub save_default: bool,
}

pub enum UiAction {
    None,
    SubmitPrompt(String),
    Connect,
    ImportNative(String),
    OpenSessionHistory(Uuid),
    LoadOlderHistory,
    JumpLatestHistory,
    CancelTurn,
    ResolvePermission(Uuid, PermissionDecision),
    ResolveForm(Uuid, FormDecision),
    OpenSetup(SetupStep),
    OpenQuickCommand,
    OpenQuickRegistry,
    OpenModelPicker(String),
    OpenFormModelPicker,
    SyncRegistry,
    ProbeHarness {
        label: String,
        harness_id: Option<String>,
        harness: Harness,
        in_form: bool,
    },
    ProbeActiveHarnessForPicker(String),
    SaveHarness {
        original_id: Option<String>,
        id: String,
        harness: Harness,
        discovered_models: Vec<SessionModel>,
        auto_detect: bool,
    },
    DeleteHarness(String),
    SetHarnessDefaultModel {
        id: String,
        model_id: Option<String>,
    },
    SelectDefaultHarness(String),
    ApplyFusion(FusionApply),
    OpenSwitchOverlay,
    SwitchHarness(String),
    SelectModel(String),
    SelectModelAndSaveDefault {
        harness_id: String,
        model_id: String,
    },
    OpenSessionsOverlay,
    ResumeSession(Uuid),
    NewSession,
    StartLogin,
    OpenFormOverlay,
    ConnectBridge {
        origin: String,
        token: String,
    },
    DisconnectBridge,
    ToggleCopyMode,
    Quit,
}

pub fn handle_paste(state: &mut TuiState, text: &str) {
    if let Some(overlay) = &mut state.overlay {
        match overlay {
            Overlay::Setup(setup) => {
                if let Some(form) = setup.form.as_mut() {
                    match form.focused_slot() {
                        HarnessFormSlot::CommandLine => form.command_line.insert_str(text),
                        HarnessFormSlot::DefaultModel => form.default_model.insert_str(text),
                        HarnessFormSlot::IdOverride => {
                            form.id_override.insert_str(text);
                            form.id_touched = !form.id_override.is_empty();
                        }
                        HarnessFormSlot::Env => form.env.insert_str(text),
                        HarnessFormSlot::Login => form.login.insert_str(text),
                        _ => {}
                    }
                } else if setup.filtering {
                    setup.filter.insert_str(text);
                }
            }
            Overlay::ModelPicker(picker) => {
                picker.query.insert_str(text);
                picker.selected = 0;
                picker.scroll = 0;
            }
            Overlay::Research { topic, .. } => topic.insert_str(text),
            Overlay::Bridge(ov) => match ov.focused {
                0 => ov.origin.insert_str(text),
                1 => ov.token.insert_str(text),
                _ => {}
            },
            _ => {}
        }
        return;
    }
    state.editor.insert_str(text);
    state.slash_selected = 0;
}

pub fn handle_key(state: &mut TuiState, key: KeyEvent, metrics: &RenderMetrics) -> UiAction {
    if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('s') {
        return UiAction::ToggleCopyMode;
    }

    if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
        if copy_active_selection(state, metrics) {
            return UiAction::None;
        }
        if state.cancel_pending_op() {
            return UiAction::None;
        }
        if let Some(overlay) = &state.overlay {
            if matches!(overlay, Overlay::Setup(setup) if setup.first_run && setup.configured.is_empty())
            {
                return UiAction::Quit;
            }
            state.overlay = None;
            state.last_ctrl_c = Some(Instant::now());
            state.set_toast(
                "Press Ctrl+C again to exit (or type /quit).",
                ToastKind::Info,
            );
            return UiAction::None;
        }
        if state.active_turn.is_some() {
            state.last_ctrl_c = None;
            return UiAction::CancelTurn;
        }
        if !state.editor.is_empty() {
            state.editor.clear();
            state.slash_selected = 0;
            state.last_ctrl_c = None;
            return UiAction::None;
        }
        let now = Instant::now();
        if state
            .last_ctrl_c
            .is_some_and(|prev| now.duration_since(prev) <= Duration::from_secs(2))
        {
            return UiAction::Quit;
        }
        state.last_ctrl_c = Some(now);
        state.set_toast(
            "Press Ctrl+C again to exit (or type /quit).",
            ToastKind::Info,
        );
        return UiAction::None;
    }
    state.last_ctrl_c = None;

    if state.overlay.is_some() {
        return handle_overlay_key(state, key);
    }

    if key.code == KeyCode::Esc
        && (state.drag_selection.take().is_some() || state.screen_selection.take().is_some())
    {
        return UiAction::None;
    }

    if key.modifiers.contains(KeyModifiers::ALT)
        && let Some(card) = state.pending_permissions.first()
    {
        if state.approval_in_grace() {
            return UiAction::None;
        }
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

    if !state.pending_permissions.is_empty() && state.editor.is_empty() {
        let card = state.pending_permissions[0].clone();
        let choices = approval_choices(&card);
        match key.code {
            KeyCode::Left => {
                state.approval_selected = state.approval_selected.saturating_sub(1);
                return UiAction::None;
            }
            KeyCode::Right => {
                if state.approval_selected + 1 < choices.len() {
                    state.approval_selected += 1;
                }
                return UiAction::None;
            }
            KeyCode::Enter if !state.approval_in_grace() => {
                if let Some((hotkey, _)) = choices.get(state.approval_selected) {
                    return UiAction::ResolvePermission(
                        card.decision_id,
                        hotkey_to_decision(hotkey),
                    );
                }
            }
            KeyCode::Char('y') if card.can_approve && !state.approval_in_grace() => {
                return UiAction::ResolvePermission(card.decision_id, PermissionDecision::Approve);
            }
            KeyCode::Char('a') if card.can_always_this_session && !state.approval_in_grace() => {
                return UiAction::ResolvePermission(
                    card.decision_id,
                    PermissionDecision::AlwaysThisSession,
                );
            }
            KeyCode::Char('n') if !state.approval_in_grace() => {
                return UiAction::ResolvePermission(card.decision_id, PermissionDecision::Deny);
            }
            KeyCode::Esc if !state.approval_in_grace() => {
                return UiAction::ResolvePermission(card.decision_id, PermissionDecision::Cancel);
            }
            _ => {}
        }
    }

    if key.modifiers.contains(KeyModifiers::CONTROL) {
        return match key.code {
            KeyCode::Char('p') => UiAction::OpenSetup(SetupStep::Tiers),
            KeyCode::Char('o') => UiAction::OpenSetup(SetupStep::Harnesses),
            KeyCode::Char('k') => {
                if state.editor.is_empty() {
                    UiAction::OpenModelPicker(String::new())
                } else {
                    state.editor.delete_to_line_end();
                    UiAction::None
                }
            }
            KeyCode::Char('r') => UiAction::OpenSessionsOverlay,
            KeyCode::Char('f') => UiAction::OpenFormOverlay,
            KeyCode::Char('x') => UiAction::CancelTurn,
            KeyCode::Char('w') => {
                if state.editor.is_empty() {
                    state.show_workers_pane = !state.show_workers_pane;
                } else {
                    state.editor.delete_word_back();
                    state.slash_selected = 0;
                }
                UiAction::None
            }
            KeyCode::Char('a') => {
                state.editor.move_line_start();
                UiAction::None
            }
            KeyCode::Char('e') => {
                state.editor.move_line_end();
                UiAction::None
            }
            KeyCode::Char('u') => {
                state.editor.delete_to_line_start();
                state.slash_selected = 0;
                UiAction::None
            }
            KeyCode::Char('j') => {
                state.editor.insert_char('\n');
                UiAction::None
            }
            _ => UiAction::None,
        };
    }

    if key.modifiers.contains(KeyModifiers::ALT) {
        return match key.code {
            KeyCode::Char('b') | KeyCode::Left => {
                state.editor.move_word_left();
                UiAction::None
            }
            KeyCode::Char('f') | KeyCode::Right => {
                state.editor.move_word_right();
                UiAction::None
            }
            KeyCode::Enter => {
                state.editor.insert_char('\n');
                UiAction::None
            }
            _ => UiAction::None,
        };
    }

    let slash_matches = match_slash_commands(state.editor.text());
    if !slash_matches.is_empty() {
        match key.code {
            KeyCode::Up => {
                state.slash_selected = state.slash_selected.saturating_sub(1);
                return UiAction::None;
            }
            KeyCode::Down => {
                if state.slash_selected + 1 < slash_matches.len() {
                    state.slash_selected += 1;
                }
                return UiAction::None;
            }
            KeyCode::Tab => {
                let idx = state.slash_selected.min(slash_matches.len() - 1);
                state.editor.set_text(slash_matches[idx].name.to_owned());
                state.slash_selected = 0;
                return UiAction::None;
            }
            KeyCode::Esc => {
                state.editor.clear();
                state.slash_selected = 0;
                return UiAction::None;
            }
            KeyCode::Enter => {
                let idx = state.slash_selected.min(slash_matches.len() - 1);
                let chosen = slash_matches[idx].name;
                state.editor.clear();
                state.slash_selected = 0;
                return dispatch_composer_line(state, chosen);
            }
            _ => {}
        }
    }

    match key.code {
        KeyCode::Esc => {
            if state.cancel_pending_op() {
                UiAction::None
            } else if state.active_turn.is_some() {
                UiAction::CancelTurn
            } else {
                UiAction::None
            }
        }
        KeyCode::PageUp => {
            let max_scroll = metrics
                .total_lines
                .saturating_sub(metrics.transcript_area.height as usize);
            let next = state.scroll_from_bottom.saturating_add(8);
            state.scroll_from_bottom = if max_scroll == 0 && state.scroll_from_bottom > 0 {
                next
            } else {
                next.min(max_scroll)
            };
            if state.scroll_from_bottom >= max_scroll && state.session_history.can_load_older() {
                UiAction::LoadOlderHistory
            } else {
                UiAction::None
            }
        }
        KeyCode::PageDown => {
            state.scroll_from_bottom = state.scroll_from_bottom.saturating_sub(8);
            UiAction::None
        }
        KeyCode::Home => {
            state.editor.move_line_start();
            UiAction::None
        }
        KeyCode::End => {
            if state.editor.is_empty() {
                if state.session_history.truncated_newer {
                    return UiAction::JumpLatestHistory;
                }
                state.scroll_from_bottom = 0;
            } else {
                state.editor.move_line_end();
            }
            UiAction::None
        }
        KeyCode::Left => {
            state.editor.move_left();
            UiAction::None
        }
        KeyCode::Right => {
            state.editor.move_right();
            UiAction::None
        }
        KeyCode::Up => {
            if !state.editor.is_on_first_line() {
                state.editor.move_up();
            } else if !state.history.is_empty() {
                let next = match state.history_index {
                    None => state.history.len() - 1,
                    Some(index) => index.saturating_sub(1),
                };
                state.history_index = Some(next);
                state.editor.set_text(state.history[next].clone());
            }
            UiAction::None
        }
        KeyCode::Down => {
            if !state.editor.is_on_last_line() {
                state.editor.move_down();
            } else if let Some(index) = state.history_index {
                if index + 1 < state.history.len() {
                    state.history_index = Some(index + 1);
                    state.editor.set_text(state.history[index + 1].clone());
                } else {
                    state.history_index = None;
                    state.editor.clear();
                }
            }
            UiAction::None
        }
        KeyCode::Enter => {
            if key.modifiers.contains(KeyModifiers::SHIFT) {
                state.editor.insert_char('\n');
                return UiAction::None;
            }
            let text = state.editor.take_trimmed();
            state.history_index = None;
            state.slash_selected = 0;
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
            state.editor.backspace();
            state.slash_selected = 0;
            UiAction::None
        }
        KeyCode::Delete => {
            state.editor.delete();
            state.slash_selected = 0;
            UiAction::None
        }
        KeyCode::Char(ch) => {
            state.editor.insert_char(ch);
            state.slash_selected = 0;
            UiAction::None
        }
        _ => UiAction::None,
    }
}

pub fn hotkey_to_decision(hotkey: &str) -> PermissionDecision {
    match hotkey {
        "y" => PermissionDecision::Approve,
        "a" => PermissionDecision::AlwaysThisSession,
        "n" => PermissionDecision::Deny,
        _ => PermissionDecision::Cancel,
    }
}

pub fn dispatch_composer_line(state: &mut TuiState, text: &str) -> UiAction {
    if text == "/quit" || text == "/exit" {
        return UiAction::Quit;
    }
    if text == "/help" {
        state.overlay = Some(Overlay::Help { scroll: 0 });
        return UiAction::None;
    }
    if text == "/cancel" || text == "/cancel-turn" {
        return UiAction::CancelTurn;
    }
    if text == "/login" {
        return UiAction::StartLogin;
    }
    if text == "/workers" {
        state.show_workers_pane = !state.show_workers_pane;
        return UiAction::None;
    }
    if text == "/connect" || text == "/live" {
        return UiAction::Connect;
    }
    if let Some(native) = text.strip_prefix("/import ") {
        let native = native.trim();
        if !native.is_empty() {
            return UiAction::ImportNative(native.to_owned());
        }
        return UiAction::None;
    }
    if text == "/new" || text == "/clear" {
        return UiAction::NewSession;
    }
    if text == "/resume" || text == "/sessions" {
        return UiAction::OpenSessionsOverlay;
    }
    if text == "/harnesses" || text == "/config" || text == "/setup" {
        return UiAction::OpenSetup(SetupStep::Harnesses);
    }
    if text == "/tiers" || text == "/tier" || text == "/fusion" {
        return UiAction::OpenSetup(SetupStep::Tiers);
    }
    if text == "/model" {
        return UiAction::OpenModelPicker(String::new());
    }
    if let Some(query) = text.strip_prefix("/model ") {
        let query = query.trim();
        if query.eq_ignore_ascii_case("tiers") || query.eq_ignore_ascii_case("fusion") {
            return UiAction::OpenSetup(SetupStep::Tiers);
        }
        if state.controls.models.iter().any(|model| model.id == query) {
            return UiAction::SelectModel(query.to_owned());
        }
        return UiAction::OpenModelPicker(query.to_owned());
    }
    if text == "/bridge" {
        state.overlay = Some(Overlay::Bridge(BridgeOverlay {
            origin: TextInput::default(),
            token: TextInput::default(),
            focused: 0,
            connected: state.bridge_active,
            error: String::new(),
        }));
        return UiAction::None;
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
    if text == "/research" {
        state.overlay = Some(Overlay::Research {
            depth: ResearchDepth::Standard,
            topic: TextInput::default(),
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
            topic: TextInput::new(rest.trim()),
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
    state.scroll_from_bottom = 0;
    UiAction::SubmitPrompt(text.to_owned())
}

fn copy_active_selection(state: &mut TuiState, metrics: &RenderMetrics) -> bool {
    if let Some(sel) = state.drag_selection.take()
        && let Some(text) = extract_markdown(&metrics.transcript_cache.lines, &sel)
    {
        let _ = copy_text(&text);
        let lines = text.lines().count().max(1);
        let chars = text.chars().count();
        state.set_toast(
            format!("Copied ({lines} line(s), {chars} chars)"),
            ToastKind::Success,
        );
        return true;
    }
    if let Some(sel) = state.screen_selection.take()
        && let Some(buf) = metrics.frame_buffer.as_ref()
        && let Some(text) = extract_screen_text(buf, &sel)
    {
        let _ = copy_text(&text);
        let lines = text.lines().count().max(1);
        state.set_toast(format!("Copied ({lines} line(s))"), ToastKind::Success);
        return true;
    }
    false
}
