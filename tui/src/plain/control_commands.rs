use std::sync::atomic::Ordering;

use acpc_core::model_effort::{
    persist_remembered_thought_level, restore_remembered_thought_level_for_tier,
};
use acpc_core::orchestration::OrchestrationSession;
use acpc_core::{LocalEventStore, Session};
use rust_i18n::t;
use uuid::Uuid;

use super::export::export_plain_transcript;
use crate::cli::terminal_output::write_stderr_line;
use crate::strings::cli;
use crate::terminal_session::TerminalSessionContext;

pub(super) async fn reset_orchestration_after_switch(
    previous_harness: &str,
    context: &TerminalSessionContext,
    orch_session: &mut OrchestrationSession,
) {
    if context.current_harness != previous_harness {
        let old = std::mem::take(orch_session);
        old.shutdown().await;
    }
}

pub(super) async fn handle_model_command(
    session: &mut Session,
    store: &LocalEventStore,
    context: &TerminalSessionContext,
    arg: &str,
) {
    if arg.is_empty() {
        let search = session.controls().search_models("");
        if search.matches.is_empty() {
            write_stderr_line(t!(
                cli::PLAIN_MODELS_SEARCH_SUMMARY,
                guidance = search.guidance.unwrap_or_default(),
                total = search.total_available
            ));
        } else {
            write_stderr_line(t!(
                cli::PLAIN_AVAILABLE_MODELS,
                total = search.total_available
            ));
            for model in search.matches {
                let marker =
                    if session.controls().current_model.as_deref() == Some(model.id.as_str()) {
                        "*"
                    } else {
                        " "
                    };
                write_stderr_line(format_args!(" {marker} {}  {}", model.id, model.name));
            }
        }
        return;
    }
    if session
        .controls()
        .models
        .iter()
        .any(|model| model.id == arg)
    {
        match session.set_model(arg).await {
            Ok(()) => {
                restore_remembered_thought_level_for_tier(
                    session,
                    store,
                    context.current_harness.as_str(),
                    Some(arg),
                    Some(acpc_protocol::orchestration::Tier::Lead),
                )
                .await;
                write_stderr_line(t!(cli::PLAIN_MODEL_SET, model = arg));
            }
            Err(error) => write_stderr_line(t!(cli::PLAIN_MODEL_UPDATE_FAILED, error = error)),
        }
        return;
    }
    let search = session.controls().search_models(arg);
    if search.matches.is_empty() {
        write_stderr_line(t!(cli::PLAIN_NO_MATCHING_MODELS, query = arg));
    } else {
        for model in search.matches {
            write_stderr_line(format_args!("  {}  {}", model.id, model.name));
        }
    }
}

pub(super) async fn handle_effort_command(
    session: &mut Session,
    store: &LocalEventStore,
    logical_session_id: Uuid,
    arg: &str,
) {
    let Some(option) = session.controls().thought_level_option().cloned() else {
        write_stderr_line(t!(cli::PLAIN_NO_EFFORT_LEVELS));
        return;
    };
    let Some(choices) = option.select_options() else {
        write_stderr_line(t!(cli::PLAIN_NO_SELECTABLE_EFFORT_LEVELS));
        return;
    };
    let Some(highest) = choices.last() else {
        write_stderr_line(t!(cli::PLAIN_EFFORT_LEVELS_EMPTY));
        return;
    };
    let selected = if arg.is_empty() {
        let current = option.current_value_str().unwrap_or("");
        let next_index = choices
            .iter()
            .position(|choice| {
                choice.value.eq_ignore_ascii_case(current)
                    || choice.name.eq_ignore_ascii_case(current)
            })
            .map_or(0, |index| index + 1);
        choices.get(next_index).unwrap_or(highest).value.clone()
    } else {
        match choices
            .iter()
            .find(|choice| {
                choice.value.eq_ignore_ascii_case(arg) || choice.name.eq_ignore_ascii_case(arg)
            })
            .map(|choice| choice.value.clone())
        {
            Some(value) => value,
            None => {
                let valid = choices
                    .iter()
                    .map(|choice| choice.value.as_str())
                    .collect::<Vec<_>>()
                    .join(", ");
                write_stderr_line(t!(cli::PLAIN_UNKNOWN_EFFORT, level = arg, valid = valid));
                return;
            }
        }
    };
    match session.set_thought_level(&selected).await {
        Ok(()) => {
            persist_remembered_thought_level(session, store, logical_session_id, &selected).await;
            write_stderr_line(t!(cli::PLAIN_EFFORT_SET, level = selected));
        }
        Err(error) => write_stderr_line(t!(cli::PLAIN_EFFORT_FAILED, error = error)),
    }
}

pub(super) fn handle_detail_command(context: &TerminalSessionContext, level: &str) {
    match level {
        "full" => {
            context.detail_full.store(true, Ordering::Relaxed);
            write_stderr_line(t!(cli::PLAIN_DETAIL_FULL));
        }
        "concise" | "" => {
            context.detail_full.store(false, Ordering::Relaxed);
            write_stderr_line(t!(cli::PLAIN_DETAIL_CONCISE));
        }
        other => write_stderr_line(t!(cli::PLAIN_UNKNOWN_DETAIL_LEVEL, level = other)),
    }
}

pub(super) async fn handle_export_command(
    store: &LocalEventStore,
    logical_session_id: Uuid,
    path: &str,
) {
    let relative = if path.is_empty() {
        let id = logical_session_id.to_string();
        format!("acpc-session-{}.md", id.get(..8).unwrap_or(&id))
    } else {
        path.to_owned()
    };
    match export_plain_transcript(store, logical_session_id, &relative).await {
        Ok(path) => write_stderr_line(t!(cli::PLAIN_EXPORTED, path = path)),
        Err(error) => write_stderr_line(t!(cli::PLAIN_EXPORT_FAILED, error = error)),
    }
}
