use acpc_protocol::approvals::PermissionDecision;
use acpc_protocol::capabilities::{ResearchDepth, format_research_command};

use crate::tui_app::input::UiAction;
use crate::tui_app::overlay_state::{BridgeOverlay, Overlay, SetupStep};
use crate::tui_app::state::{ToastKind, TuiState};
use crate::tui_app::text_input::TextInput;
use crate::tui_app::theme::ThemeId;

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
    if text == "/fork" {
        return UiAction::ForkSession { up_to_seq: None };
    }
    if text == "/tree" || text == "/rewind" {
        return UiAction::OpenTreeOverlay;
    }
    if text == "/copy" || text.starts_with("/copy ") {
        let arg = text.strip_prefix("/copy").unwrap_or("").trim();
        let copied: Option<(String, &'static str)> = match arg {
            "" | "last" => crate::tui_app::transcript_copy::last_assistant_message(state)
                .map(|text| (text, "message")),
            "code" => crate::tui_app::transcript_copy::last_code_block(state)
                .map(|text| (text, "code block")),
            "all" => {
                let rendered = crate::tui_app::transcript_copy::transcript_text(state, None, false);
                (!rendered.is_empty()).then_some((rendered, "transcript"))
            }
            _ => {
                state.set_toast("Usage: /copy [last|code|all]".to_owned(), ToastKind::Info);
                return UiAction::None;
            }
        };
        let Some((rendered, label)) = copied else {
            state.set_toast("Nothing to copy".to_owned(), ToastKind::Info);
            return UiAction::None;
        };
        let lines = rendered.lines().count().max(1);
        let bytes = rendered.len();
        let _ = crate::tui_app::clipboard::copy_text(&rendered);
        state.set_toast(
            format!("Copied {label} ({lines} line(s), {bytes} bytes)"),
            ToastKind::Success,
        );
        return UiAction::None;
    }
    if text == "/export" || text.starts_with("/export ") {
        let arg = text.strip_prefix("/export").unwrap_or("").trim();
        return UiAction::ExportTranscript {
            path: (!arg.is_empty()).then(|| arg.to_owned()),
        };
    }
    if text == "/login" {
        return UiAction::StartLogin;
    }
    if text == "/workers" {
        state.toggle_workers_pane();
        return UiAction::None;
    }
    if text == "/connect" || text == "/live" {
        return UiAction::Connect;
    }
    if text == "/import" {
        state.editor.set_text("/import ".to_owned());
        return UiAction::None;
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
        return crate::tui_app::preference_actions::open_tier_or_model_picker(state, String::new());
    }
    if let Some(query) = text.strip_prefix("/model ") {
        let query = query.trim();
        if query.eq_ignore_ascii_case("tiers") || query.eq_ignore_ascii_case("fusion") {
            return UiAction::OpenSetup(SetupStep::Tiers);
        }
        return crate::tui_app::preference_actions::open_tier_or_model_picker(
            state,
            query.to_owned(),
        );
    }
    if text == "/mode" {
        return UiAction::OpenModePicker;
    }
    if let Some(mode) = text.strip_prefix("/mode ") {
        let mode = mode.trim();
        if !mode.is_empty() {
            return UiAction::SetMode(mode.to_owned());
        }
        return UiAction::OpenModePicker;
    }
    if text == "/effort" {
        return crate::tui_app::preference_actions::open_tier_or_effort_picker(state, None);
    }
    if let Some(level) = text.strip_prefix("/effort ") {
        let level = level.trim();
        return crate::tui_app::preference_actions::open_tier_or_effort_picker(
            state,
            (!level.is_empty()).then(|| level.to_owned()),
        );
    }
    if text == "/theme" {
        state.set_toast(
            format!(
                "Theme: {} · use /theme <{}>",
                crate::tui_app::theme::active_theme().as_str(),
                ThemeId::names()
            ),
            ToastKind::Info,
        );
        return UiAction::None;
    }
    if let Some(name) = text.strip_prefix("/theme ") {
        let name = name.trim();
        if let Some(theme) = ThemeId::parse(name) {
            return UiAction::SetTheme(theme);
        }
        state.set_toast(
            format!("Unknown theme '{name}'. Use {}.", ThemeId::names()),
            ToastKind::Error,
        );
        return UiAction::None;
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
            focused: 1,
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
            focused: 1,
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
    state.scroll_transcript_bottom();
    UiAction::SubmitPrompt(text.to_owned())
}
