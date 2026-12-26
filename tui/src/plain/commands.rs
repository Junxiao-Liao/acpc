use std::time::Duration;

use acpc_core::harness_login::HarnessLoginAttempt;
use acpc_core::{DEFAULT_MODEL_EFFORT_KEY, LocalEventStore, TierCandidate, TierPreferenceValues};
use acpc_protocol::capabilities::HarnessLoginStatus;
use acpc_protocol::orchestration::Tier;
use rust_i18n::t;
use tokio::time::timeout;

use crate::cli::terminal_output::write_stderr_line;
use crate::strings::{app, cli};
use crate::terminal_session::TerminalSessionContext;

const INTERRUPT_ARRIVES_WITHIN: Duration = Duration::from_millis(100);

pub(super) fn split_tier_prefix(arg: &str) -> (Option<Tier>, &str) {
    let Some((first, rest)) = arg.split_once(char::is_whitespace) else {
        return (None, arg);
    };
    match Tier::parse(first) {
        Some(tier) => (Some(tier), rest.trim()),
        None => (None, arg),
    }
}

fn addressed_candidate(context: &TerminalSessionContext, tier: Tier) -> Option<TierCandidate> {
    match context.sole_candidate(tier) {
        Ok(Some(candidate)) => Some(candidate),
        Ok(None) => {
            write_stderr_line(t!(cli::PLAIN_TIER_NOT_ACTIVE, tier = tier.as_str()));
            None
        }
        Err(error) => {
            write_stderr_line(error);
            None
        }
    }
}

pub(crate) fn with_saved_values(
    candidate: TierCandidate,
    saved: TierPreferenceValues,
) -> TierCandidate {
    candidate
        .with_model(saved.model_id)
        .with_effort(saved.effort)
}

pub(super) async fn handle_tier_model_command(
    store: &LocalEventStore,
    context: &mut TerminalSessionContext,
    tier: Tier,
    arg: &str,
) {
    let Some(candidate) = addressed_candidate(context, tier) else {
        return;
    };
    let harness_id = candidate.harness_id.clone();
    let model_id = arg.trim();
    if model_id.is_empty() {
        let saved = store
            .get_tier_preferences(tier, &harness_id)
            .await
            .ok()
            .and_then(|values| values.model_id);
        match candidate.model_id.or(saved) {
            Some(model) => write_stderr_line(t!(
                cli::PLAIN_TIER_MODEL_CURRENT,
                tier = tier.as_str(),
                model = model,
                harness = harness_id
            )),
            None => write_stderr_line(t!(
                cli::PLAIN_TIER_MODEL_NONE,
                tier = tier.as_str(),
                harness = harness_id
            )),
        }
        return;
    }
    match store
        .set_tier_preferences(tier, &harness_id, Some(model_id), None, None)
        .await
    {
        Ok(saved) => {
            context.adopt_candidate(tier, with_saved_values(candidate, saved));
            write_stderr_line(t!(
                cli::PLAIN_TIER_MODEL_SAVED,
                tier = tier.as_str(),
                model = model_id,
                harness = harness_id
            ));
        }
        Err(error) => write_stderr_line(t!(app::TIER_MODEL_UPDATE_FAILED, error = error)),
    }
}

pub(super) async fn handle_tier_effort_command(
    store: &LocalEventStore,
    context: &mut TerminalSessionContext,
    tier: Tier,
    arg: &str,
) {
    let Some(candidate) = addressed_candidate(context, tier) else {
        return;
    };
    let harness_id = candidate.harness_id.clone();
    let level = arg.trim();
    if level.is_empty() {
        write_stderr_line(t!(cli::PLAIN_EFFORT_USAGE, tier = tier.as_str()));
        return;
    }
    let saved_model_id = store
        .get_tier_preferences(tier, &harness_id)
        .await
        .ok()
        .and_then(|values| values.model_id);
    let model_id = candidate.model_id.clone().or(saved_model_id);
    let effort_model_id = model_id
        .clone()
        .unwrap_or_else(|| DEFAULT_MODEL_EFFORT_KEY.to_owned());
    match store
        .set_tier_model_effort(tier, &harness_id, &effort_model_id, level)
        .await
    {
        Ok(()) => {
            let effort = Some(level.to_owned());
            context.adopt_candidate(tier, candidate.with_effort(effort));
            if let Some(model) = model_id {
                write_stderr_line(t!(
                    cli::PLAIN_TIER_EFFORT_SAVED,
                    tier = tier.as_str(),
                    level = level,
                    harness = harness_id,
                    model = model
                ));
            } else {
                write_stderr_line(t!(
                    cli::PLAIN_TIER_DEFAULT_EFFORT_SAVED,
                    tier = tier.as_str(),
                    level = level,
                    harness = harness_id
                ));
            }
        }
        Err(error) => write_stderr_line(t!(cli::PLAIN_EFFORT_NOT_CHANGED, error = error)),
    }
}

pub(super) async fn handle_login_command(
    store: &LocalEventStore,
    context: &TerminalSessionContext,
) {
    let Ok(registry) = store.load_registry().await else {
        write_stderr_line(t!(app::LOGIN_DB_UNAVAILABLE));
        return;
    };
    let harness = match registry.harness(context.current_harness.as_str()) {
        Ok(harness) => harness,
        Err(error) => {
            write_stderr_line(t!(app::LOGIN_FAILED, error = error));
            return;
        }
    };
    let Some(config) = harness.login() else {
        write_stderr_line(t!(
            app::NO_LOGIN_COMMAND_CONFIGURED,
            id = context.current_harness
        ));
        return;
    };
    let attempt = match HarnessLoginAttempt::start(config, harness.env()) {
        Ok(attempt) => attempt,
        Err(error) => {
            write_stderr_line(t!(app::LOGIN_FAILED, error = error));
            return;
        }
    };
    let mut last_printed = String::new();
    let interrupt = tokio::signal::ctrl_c();
    tokio::pin!(interrupt);
    let mut interrupted = false;
    loop {
        let status = attempt.status().await;
        match status {
            HarnessLoginStatus::Pending => {}
            HarnessLoginStatus::AwaitingUser { url, code, message } => {
                let rendered = t!(
                    cli::PLAIN_LOGIN_AWAITING,
                    url = url.unwrap_or_default(),
                    code = code.unwrap_or(message)
                )
                .into_owned();
                if rendered != last_printed {
                    write_stderr_line(&rendered);
                    last_printed = rendered;
                }
            }
            HarnessLoginStatus::Succeeded { message } => {
                write_stderr_line(message);
                return;
            }
            HarnessLoginStatus::Failed { message } => {
                let cancelled = interrupted
                    || timeout(INTERRUPT_ARRIVES_WITHIN, &mut interrupt)
                        .await
                        .is_ok();
                if cancelled {
                    write_stderr_line(t!(cli::PLAIN_LOGIN_CANCELLED));
                } else {
                    write_stderr_line(message);
                }
                return;
            }
        }
        tokio::select! {
            _ = &mut interrupt, if !interrupted => {
                interrupted = true;
                attempt.cancel();
            }
            () = tokio::time::sleep(Duration::from_millis(30)) => {}
        }
    }
}
