use rust_i18n::t;

use crate::strings::commands;
use crate::tui_app::commands::resolve_slash_command;
use crate::tui_app::input::UiAction;
use crate::tui_app::overlay_state::Overlay;
use crate::tui_app::state::{ToastKind, TuiState};
use crate::tui_app::theme::ThemeId;

fn dispatch_copy(state: &mut TuiState, arg: &str) -> UiAction {
    let copied: Option<(String, std::borrow::Cow<'static, str>)> = match arg {
        "" | "last" => crate::tui_app::transcript_copy::last_assistant_message(state)
            .map(|text| (text, t!(commands::LABEL_MESSAGE))),
        "code" => crate::tui_app::transcript_copy::last_code_block(state)
            .map(|text| (text, t!(commands::LABEL_CODE_BLOCK))),
        "all" => {
            let rendered = crate::tui_app::transcript_copy::transcript_text(state, None, false);
            (!rendered.is_empty()).then_some((rendered, t!(commands::LABEL_TRANSCRIPT)))
        }
        _ => {
            state.set_toast(t!(commands::COPY_USAGE).into_owned(), ToastKind::Info);
            return UiAction::None;
        }
    };
    let Some((rendered, label)) = copied else {
        state.set_toast(t!(commands::NOTHING_TO_COPY).into_owned(), ToastKind::Info);
        return UiAction::None;
    };
    let lines = rendered.lines().count().max(1);
    let bytes = rendered.len();
    let _ = crate::tui_app::clipboard::copy_text(&rendered);
    state.set_toast(
        t!(
            commands::COPIED,
            label = label,
            lines = lines,
            bytes = bytes
        )
        .into_owned(),
        ToastKind::Success,
    );
    UiAction::None
}

fn dispatch_theme(state: &mut TuiState, arg: &str) -> UiAction {
    if arg.is_empty() {
        state.set_toast(
            t!(
                commands::THEME_STATUS,
                current = crate::tui_app::theme::active_theme().as_str(),
                names = ThemeId::names()
            )
            .into_owned(),
            ToastKind::Info,
        );
        return UiAction::None;
    }
    if let Some(theme) = ThemeId::parse(arg) {
        return UiAction::SetTheme(theme);
    }
    state.set_toast(
        t!(commands::UNKNOWN_THEME, arg = arg, names = ThemeId::names()).into_owned(),
        ToastKind::Error,
    );
    UiAction::None
}

pub fn dispatch_composer_line(state: &mut TuiState, text: &str) -> UiAction {
    let trimmed = text.trim_end();
    if !trimmed.starts_with('/') {
        state.scroll_transcript_bottom();
        return UiAction::SubmitPrompt(trimmed.to_owned());
    }
    let mut parts = trimmed.splitn(2, char::is_whitespace);
    let token = parts.next().unwrap_or("");
    let arg = parts.next().unwrap_or("").trim();
    if let Some(command) = resolve_slash_command(token) {
        match command.name {
            "/copy" => return dispatch_copy(state, arg),
            "/export" => {
                return UiAction::ExportTranscript {
                    path: (!arg.is_empty()).then(|| arg.to_owned()),
                };
            }
            "/theme" => return dispatch_theme(state, arg),
            _ if arg.is_empty() => {
                return match command.name {
                    "/connect" => UiAction::OpenConnect,
                    "/tiers" => UiAction::OpenTiers,
                    "/resume" => UiAction::OpenSessionsOverlay,
                    "/new" => UiAction::NewSession,
                    "/bridge" => UiAction::OpenBridgeOverlay,
                    "/fork" => UiAction::ForkSession { up_to_seq: None },
                    "/tree" => UiAction::OpenTreeOverlay,
                    "/help" => {
                        state.overlay = Some(Overlay::Help { scroll: 0 });
                        UiAction::None
                    }
                    _ => UiAction::None,
                };
            }
            _ => {}
        }
    }
    state.scroll_transcript_bottom();
    UiAction::SubmitPrompt(trimmed.to_owned())
}
