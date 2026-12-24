use std::time::Duration;

use acpc_core::harness_login::HarnessLoginAttempt;
use acpc_core::{DEFAULT_MODEL_EFFORT_KEY, LocalEventStore};
use acpc_protocol::capabilities::HarnessLoginStatus;
use rust_i18n::t;

use crate::strings::cli;
use crate::terminal_session::TerminalSessionContext;

pub(super) fn split_tier_prefix(arg: &str) -> (Option<acpc_protocol::orchestration::Tier>, &str) {
    let Some((first, rest)) = arg.split_once(char::is_whitespace) else {
        return (None, arg);
    };
    match acpc_protocol::orchestration::Tier::parse(first) {
        Some(tier) => (Some(tier), rest.trim()),
        None => (None, arg),
    }
}

pub(super) async fn handle_tier_model_command(
    store: &LocalEventStore,
    context: &TerminalSessionContext,
    tier: acpc_protocol::orchestration::Tier,
    arg: &str,
) {
    let Some(harness_id) = context.tier_harness(tier) else {
        eprintln!("{}", t!(cli::PLAIN_TIER_NOT_ACTIVE, tier = tier.as_str()));
        return;
    };
    let model_id = arg.trim();
    if model_id.is_empty() {
        let saved = store
            .get_tier_preferences(tier, &harness_id)
            .await
            .ok()
            .and_then(|values| values.model_id);
        match saved {
            Some(model) => eprintln!(
                "{}",
                t!(
                    cli::PLAIN_TIER_MODEL_CURRENT,
                    tier = tier.as_str(),
                    model = model,
                    harness = harness_id
                )
            ),
            None => eprintln!(
                "{}",
                t!(
                    cli::PLAIN_TIER_MODEL_NONE,
                    tier = tier.as_str(),
                    harness = harness_id
                )
            ),
        }
        return;
    }
    match store
        .set_tier_preferences(tier, &harness_id, Some(model_id), None, None)
        .await
    {
        Ok(_) => eprintln!(
            "{}",
            t!(
                cli::PLAIN_TIER_MODEL_SAVED,
                tier = tier.as_str(),
                model = model_id,
                harness = harness_id
            )
        ),
        Err(error) => eprintln!("{}", t!(cli::PLAIN_MODEL_SAVE_FAILED, error = error)),
    }
}

pub(super) async fn handle_tier_effort_command(
    store: &LocalEventStore,
    context: &TerminalSessionContext,
    tier: acpc_protocol::orchestration::Tier,
    arg: &str,
) {
    let Some(harness_id) = context.tier_harness(tier) else {
        eprintln!("{}", t!(cli::PLAIN_TIER_NOT_ACTIVE, tier = tier.as_str()));
        return;
    };
    let level = arg.trim();
    if level.is_empty() {
        eprintln!("{}", t!(cli::PLAIN_EFFORT_USAGE, tier = tier.as_str()));
        return;
    }
    let model_id = store
        .get_tier_preferences(tier, &harness_id)
        .await
        .ok()
        .and_then(|values| values.model_id);
    let effort_model_id = model_id
        .clone()
        .unwrap_or_else(|| DEFAULT_MODEL_EFFORT_KEY.to_owned());
    match store
        .set_tier_model_effort(tier, &harness_id, &effort_model_id, level)
        .await
    {
        Ok(()) => {
            if let Some(model) = model_id {
                eprintln!(
                    "{}",
                    t!(
                        cli::PLAIN_TIER_EFFORT_SAVED,
                        tier = tier.as_str(),
                        level = level,
                        harness = harness_id,
                        model = model
                    )
                );
            } else {
                eprintln!(
                    "{}",
                    t!(
                        cli::PLAIN_TIER_DEFAULT_EFFORT_SAVED,
                        tier = tier.as_str(),
                        level = level,
                        harness = harness_id
                    )
                );
            }
        }
        Err(error) => eprintln!("{}", t!(cli::PLAIN_EFFORT_SAVE_FAILED, error = error)),
    }
}

pub(super) async fn handle_login_command(
    store: &LocalEventStore,
    context: &TerminalSessionContext,
) {
    let Ok(registry) = store.load_registry().await else {
        eprintln!("{}", t!(cli::PLAIN_LOGIN_REGISTRY_UNAVAILABLE));
        return;
    };
    let Ok(harness) = registry.harness(context.current_harness.as_str()) else {
        eprintln!("{}", t!(cli::PLAIN_LOGIN_UNKNOWN_HARNESS));
        return;
    };
    let Some(config) = harness.login() else {
        eprintln!("{}", t!(cli::PLAIN_LOGIN_NO_COMMAND));
        return;
    };
    let attempt = match HarnessLoginAttempt::start(config, harness.env()) {
        Ok(attempt) => attempt,
        Err(error) => {
            eprintln!("{}", t!(cli::PLAIN_LOGIN_FAILED, error = error));
            return;
        }
    };
    let mut last_printed = String::new();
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
                    eprintln!("{rendered}");
                    last_printed = rendered;
                }
            }
            HarnessLoginStatus::Succeeded { message } => {
                eprintln!("{message}");
                return;
            }
            HarnessLoginStatus::Failed { message } => {
                eprintln!("{message}");
                return;
            }
        }
        tokio::time::sleep(Duration::from_millis(30)).await;
    }
}
