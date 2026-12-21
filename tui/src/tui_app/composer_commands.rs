use crate::tui_app::input::UiAction;
use crate::tui_app::overlay_state::{Overlay, SetupStep};
use crate::tui_app::state::{ToastKind, TuiState};
use crate::tui_app::theme::ThemeId;

pub fn dispatch_composer_line(state: &mut TuiState, text: &str) -> UiAction {
    if text == "/help" {
        state.overlay = Some(Overlay::Help { scroll: 0 });
        return UiAction::None;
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
    if text == "/connect" || text == "/harnesses" || text == "/login" {
        return UiAction::OpenConnect;
    }
    if text == "/new" || text == "/clear" {
        return UiAction::NewSession;
    }
    if text == "/resume" || text == "/sessions" {
        return UiAction::OpenSessionsOverlay;
    }
    if text == "/tiers"
        || text == "/tier"
        || text == "/fusion"
        || text == "/model"
        || text.starts_with("/model ")
        || text == "/effort"
        || text.starts_with("/effort ")
    {
        return UiAction::OpenSetup(SetupStep::Tiers);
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
        return UiAction::OpenBridgeOverlay;
    }
    state.scroll_transcript_bottom();
    UiAction::SubmitPrompt(text.to_owned())
}
