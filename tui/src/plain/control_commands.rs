use std::path::Path;
use std::sync::atomic::Ordering;

use acpc_core::model_effort::{
    persist_remembered_thought_level, restore_remembered_thought_level_for_tier,
};
use acpc_core::{LocalEventStore, Session};
use acpc_protocol::capabilities::SessionControls;
use rust_i18n::t;
use uuid::Uuid;

use crate::cli::terminal_output::write_stderr_line;
use crate::export_file::export_conversation;
use crate::strings::{app, cli};
use crate::terminal_session::TerminalSessionContext;

pub(super) fn slash_command_argument<'a>(line: &'a str, command: &str) -> Option<&'a str> {
    let rest = line.strip_prefix(command)?;
    (rest.is_empty() || rest.starts_with(' ')).then(|| rest.trim())
}

pub(super) fn show_models(controls: &SessionControls) {
    let search = controls.search_models("");
    if search.matches.is_empty() {
        write_stderr_line(t!(cli::PLAIN_NO_MODELS));
        return;
    }
    write_stderr_line(t!(
        cli::PLAIN_AVAILABLE_MODELS,
        total = search.total_available
    ));
    for model in search.matches {
        let marker = if controls.current_model.as_deref() == Some(model.id.as_str()) {
            "*"
        } else {
            " "
        };
        write_stderr_line(format_args!(" {marker} {}  {}", model.id, model.name));
    }
}

pub(super) async fn handle_model_command(
    session: &mut Session,
    store: &LocalEventStore,
    context: &TerminalSessionContext,
    arg: &str,
) {
    if arg.is_empty() {
        show_models(session.controls());
        return;
    }
    let models = &session.controls().models;
    let is_listed = models.iter().any(|model| model.id == arg);
    let matches = session.controls().search_models(arg).matches;
    let model_id = match matches.as_slice() {
        [only] if !is_listed => only.id.clone(),
        [] if !is_listed => {
            write_stderr_line(t!(cli::PLAIN_NO_MATCHING_MODELS, query = arg));
            return;
        }
        [_, _, ..] if !is_listed => {
            for model in matches {
                write_stderr_line(format_args!("  {}  {}", model.id, model.name));
            }
            return;
        }
        _ => arg.to_owned(),
    };
    match session.set_model(&model_id).await {
        Ok(()) => {
            restore_remembered_thought_level_for_tier(
                session,
                store,
                context.current_harness.as_str(),
                Some(&model_id),
                Some(acpc_protocol::orchestration::Tier::Lead),
            )
            .await;
            write_stderr_line(t!(cli::PLAIN_MODEL_SET, model = model_id));
        }
        Err(error) => write_stderr_line(t!(app::TIER_MODEL_UPDATE_FAILED, error = error)),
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
    let choices = option.select_options().unwrap_or_default();
    let Some(highest) = choices.last() else {
        write_stderr_line(t!(cli::PLAIN_NO_EFFORT_LEVELS));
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
        Err(error) => write_stderr_line(t!(cli::PLAIN_EFFORT_NOT_CHANGED, error = error)),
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
    session_folder: &Path,
    path: &str,
) {
    match export_conversation(store, logical_session_id, session_folder, path).await {
        Ok(path) => write_stderr_line(t!(app::EXPORTED_TOAST, path = path.display())),
        Err(error) => write_stderr_line(t!(app::EXPORT_FAILED, error = format!("{error:#}"))),
    }
}
