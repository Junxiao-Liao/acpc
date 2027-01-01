use acpc_core::diagnostics::{CPU_PROFILE_SECONDS, LONGEST_CPU_PROFILE_SECONDS};
use acpc_core::orchestration::{SWARM_COMMAND, swarm_task};
use acpc_core::research::{RESEARCH_COMMAND, ResearchCommand, parse_research_command};
use rust_i18n::t;

use crate::strings::{app, commands, research};
use crate::tui_app::clipboard::copy_with_notice;
use crate::tui_app::commands::{
    PROFILE_COMMAND, SIDE_QUESTION_COMMAND, SlashMatch, harness_qualified_submission,
    is_unknown_command, resolve_slash_command,
};
use crate::tui_app::input::UiAction;
use crate::tui_app::overlay_state::Overlay;
use crate::tui_app::state::{ToastKind, TuiState};
use crate::tui_app::submitted_prompt::SubmittedPrompt;
use crate::tui_app::theme::ThemeId;
use crate::tui_app::transcript_copy::{last_assistant_message, last_code_block};

fn dispatch_copy(state: &mut TuiState, arg: &str) -> UiAction {
    let (copied, what) = match arg {
        "" | "last" => (last_assistant_message(state), app::COPIED_ANSWER),
        "code" => (last_code_block(state), app::COPIED_CODE),
        "all" => return UiAction::CopyConversation,
        _ => {
            state.set_toast(t!(commands::COPY_USAGE), ToastKind::Info);
            return UiAction::None;
        }
    };
    match copied {
        Some(text) => copy_with_notice(state, Some(what), &text),
        None => state.set_toast(t!(commands::NOTHING_TO_COPY), ToastKind::Info),
    }
    UiAction::None
}

fn dispatch_profile(state: &mut TuiState, line: &str, arg: &str) -> UiAction {
    let seconds = if arg.is_empty() {
        Ok(CPU_PROFILE_SECONDS)
    } else {
        arg.parse()
    };
    match seconds {
        Ok(seconds) if (1..=LONGEST_CPU_PROFILE_SECONDS).contains(&seconds) => {
            UiAction::TakeCpuProfile { seconds }
        }
        _ => {
            let usage = t!(commands::PROFILE_USAGE, most = LONGEST_CPU_PROFILE_SECONDS);
            refuse_line(state, line, usage.into_owned())
        }
    }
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

fn dispatch_swarm(state: &mut TuiState, task: &str) -> UiAction {
    let line = format!("{SWARM_COMMAND} {task}");
    match swarm_task(&line, state.session.orchestration.is_some()) {
        Ok(_) => {
            state.scroll_transcript_bottom();
            UiAction::SubmitPrompt(SubmittedPrompt::Message(line))
        }
        Err(usage) if task.is_empty() => {
            state.composer.editor.set_text(line);
            state.set_toast(usage.to_string(), ToastKind::Info);
            UiAction::None
        }
        Err(refusal) => refuse_line(state, &line, refusal.to_string()),
    }
}

fn dispatch_side_question(state: &mut TuiState, question: &str) -> UiAction {
    if question.is_empty() {
        let command = format!("{SIDE_QUESTION_COMMAND} ");
        state.composer.editor.set_text(command);
        state.set_toast(t!(commands::SIDE_QUESTION_USAGE), ToastKind::Info);
        return UiAction::None;
    }
    UiAction::AskSideQuestion(question.to_owned())
}

pub(crate) fn record_prompt_history(state: &mut TuiState, text: &str) {
    if state.composer.history.last().map(String::as_str) == Some(text) {
        return;
    }
    state.composer.history.push(text.to_owned());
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
                    path: arg.to_owned(),
                };
            }
            PROFILE_COMMAND => return dispatch_profile(state, trimmed, arg),
            "/theme" => return dispatch_theme(state, trimmed, arg),
            RESEARCH_COMMAND => return dispatch_research(state, trimmed),
            SWARM_COMMAND => return dispatch_swarm(state, arg),
            SIDE_QUESTION_COMMAND => return dispatch_side_question(state, arg),
            _ if arg.is_empty() => {
                return match command.name {
                    "/connect" => UiAction::OpenConnect,
                    "/tiers" => UiAction::OpenTiers,
                    "/mode" => UiAction::OpenModePicker,
                    "/resume" => UiAction::OpenSessionsOverlay,
                    "/new" => UiAction::NewSession,
                    "/remote-control" => UiAction::OpenBridgeOverlay,
                    "/fork" => UiAction::ForkSession,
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
