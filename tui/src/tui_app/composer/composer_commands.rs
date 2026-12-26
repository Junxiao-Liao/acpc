use acpc_core::research::{RESEARCH_COMMAND, ResearchCommand, parse_research_command};
use rust_i18n::t;

use crate::strings::{commands, research};
use crate::tui_app::commands::{
    SlashMatch, harness_qualified_submission, is_unknown_command, resolve_slash_command,
};
use crate::tui_app::input::UiAction;
use crate::tui_app::overlay_state::Overlay;
use crate::tui_app::state::{ToastKind, TuiState};
use crate::tui_app::submitted_prompt::SubmittedPrompt;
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

fn dispatch_theme(state: &mut TuiState, line: &str, arg: &str) -> UiAction {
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
    let message = t!(commands::UNKNOWN_THEME, arg = arg, names = ThemeId::names()).into_owned();
    refuse_line(state, line, message)
}

fn refuse_line(state: &mut TuiState, line: &str, message: String) -> UiAction {
    state.composer.editor.set_text(line.to_owned());
    state.set_toast(message, ToastKind::RefusedInput);
    UiAction::None
}

pub(crate) fn unknown_command_message(line: &str, harness: &str) -> String {
    let command = line.split_whitespace().next().unwrap_or(line);
    let message = if harness.is_empty() {
        t!(commands::UNKNOWN_COMMAND, command = command)
    } else {
        t!(
            commands::UNKNOWN_COMMAND_FOR_HARNESS,
            command = command,
            harness = harness,
            name = command.trim_start_matches('/')
        )
    };
    message.into_owned()
}

fn dispatch_research(state: &mut TuiState, line: &str) -> UiAction {
    match parse_research_command(line) {
        Some(ResearchCommand::Start { .. } | ResearchCommand::Continue { .. }) => {
            state.scroll_transcript_bottom();
            UiAction::SubmitPrompt(SubmittedPrompt::Research(line.to_owned()))
        }
        Some(ResearchCommand::Incomplete) | None => {
            state
                .composer
                .editor
                .set_text(format!("{RESEARCH_COMMAND} "));
            state.set_toast(t!(research::USAGE).into_owned(), ToastKind::Info);
            UiAction::None
        }
    }
}

pub(crate) fn record_prompt_history(state: &mut TuiState, text: &str) {
    if state.composer.history.last().map(String::as_str) == Some(text) {
        return;
    }
    state.composer.history.push(text.to_owned());
    if state.composer.history.len() > acpc_core::PROMPT_HISTORY_LIMIT {
        state.composer.history.remove(0);
    }
    if let Some(store) = state.composer.history_store.clone() {
        let cwd = state.session.local_cwd.to_string_lossy().into_owned();
        let prompt = text.to_owned();
        tokio::spawn(async move {
            let _ = store.append_prompt_history(&cwd, &prompt).await;
        });
    }
}

pub(crate) fn dispatch_slash_selection(state: &mut TuiState, chosen: &SlashMatch) -> UiAction {
    if matches!(
        &chosen.unified.source,
        acpc_core::slash_commands::SlashCommandSource::Harness { .. }
    ) {
        state.scroll_transcript_bottom();
        record_prompt_history(state, &chosen.unified.dispatch_text);
        return UiAction::SubmitPrompt(SubmittedPrompt::Message(
            chosen.unified.dispatch_text.clone(),
        ));
    }
    dispatch_composer_line(state, &chosen.unified.dispatch_text)
}

pub(crate) fn dispatch_composer_line(state: &mut TuiState, text: &str) -> UiAction {
    let trimmed = text.trim_end();
    if !trimmed.starts_with('/') {
        state.scroll_transcript_bottom();
        return UiAction::SubmitPrompt(SubmittedPrompt::Message(trimmed.to_owned()));
    }
    if let Some(scoped) = harness_qualified_submission(trimmed, &state.session.harness) {
        state.scroll_transcript_bottom();
        return UiAction::SubmitPrompt(SubmittedPrompt::Message(scoped));
    }
    if is_unknown_command(trimmed, &state.session.controls) {
        let is_starting = !state.session.session_connected && !state.session.harness.is_empty();
        if is_starting {
            state.scroll_transcript_bottom();
            return UiAction::SubmitPrompt(SubmittedPrompt::TypedCommand(trimmed.to_owned()));
        }
        let message = unknown_command_message(trimmed, &state.session.harness);
        return refuse_line(state, trimmed, message);
    }
    let mut parts = trimmed.splitn(2, char::is_whitespace);
    let token = parts.next().unwrap_or("");
    let arg = parts.next().unwrap_or("").trim();
    if let Some(command) = resolve_slash_command(token) {
        if !command.accepts_args && !arg.is_empty() {
            let message = t!(commands::TAKES_NO_ARGS, command = command.name).into_owned();
            return refuse_line(state, trimmed, message);
        }
        match command.name {
            "/copy" => return dispatch_copy(state, arg),
            "/export" => {
                return UiAction::ExportTranscript {
                    path: (!arg.is_empty()).then(|| arg.to_owned()),
                };
            }
            "/theme" => return dispatch_theme(state, trimmed, arg),
            RESEARCH_COMMAND => return dispatch_research(state, trimmed),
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
                        state.overlay.overlay = Some(Overlay::Help { scroll: 0 });
                        UiAction::None
                    }
                    _ => UiAction::None,
                };
            }
            _ => {}
        }
    }
    state.scroll_transcript_bottom();
    UiAction::SubmitPrompt(SubmittedPrompt::Message(trimmed.to_owned()))
}
