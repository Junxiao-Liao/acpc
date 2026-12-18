use std::time::Duration;

use acpc_core::LocalEventStore;
use acpc_core::harness_login::HarnessLoginAttempt;
use acpc_protocol::capabilities::HarnessLoginStatus;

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
        eprintln!(
            "{} tier is not active in the current topology.",
            tier.as_str()
        );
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
            Some(model) => eprintln!("{} model: {model} (harness '{harness_id}')", tier.as_str()),
            None => eprintln!(
                "No {} model preference saved for harness '{harness_id}'.",
                tier.as_str()
            ),
        }
        return;
    }
    match store
        .set_tier_preferences(tier, &harness_id, Some(model_id), None, None)
        .await
    {
        Ok(_) => eprintln!(
            "{} model: {model_id} saved for harness '{harness_id}'; applies to the next {} assignment.",
            tier.as_str(),
            tier.as_str()
        ),
        Err(error) => eprintln!("Model preference save failed: {error}"),
    }
}

pub(super) async fn handle_tier_effort_command(
    store: &LocalEventStore,
    context: &TerminalSessionContext,
    tier: acpc_protocol::orchestration::Tier,
    arg: &str,
) {
    let Some(harness_id) = context.tier_harness(tier) else {
        eprintln!(
            "{} tier is not active in the current topology.",
            tier.as_str()
        );
        return;
    };
    let level = arg.trim();
    if level.is_empty() {
        eprintln!(
            "Usage: /effort {} <level>; the level is validated when the assignment launches.",
            tier.as_str()
        );
        return;
    }
    let model_id = store
        .get_tier_preferences(tier, &harness_id)
        .await
        .ok()
        .and_then(|values| values.model_id);
    let Some(model_id) = model_id else {
        eprintln!(
            "Select a {} model before setting effort (see /model {} <id>).",
            tier.as_str(),
            tier.as_str()
        );
        return;
    };
    match store
        .set_tier_model_effort(tier, &harness_id, &model_id, level)
        .await
    {
        Ok(()) => eprintln!(
            "{} effort: {level} saved for {harness_id}/{model_id}; applies to the next {} assignment.",
            tier.as_str(),
            tier.as_str()
        ),
        Err(error) => eprintln!("Effort save failed: {error}"),
    }
}

pub(super) async fn handle_login_command(
    store: &LocalEventStore,
    context: &TerminalSessionContext,
) {
    let Ok(registry) = store.load_registry().await else {
        eprintln!("Login failed: registry unavailable");
        return;
    };
    let Ok(harness) = registry.harness(context.current_harness.as_str()) else {
        eprintln!("Login failed: unknown harness");
        return;
    };
    let Some(config) = harness.login() else {
        eprintln!("Current harness has no configured login command.");
        return;
    };
    let attempt = match HarnessLoginAttempt::start(config, harness.env()) {
        Ok(attempt) => attempt,
        Err(error) => {
            eprintln!("Login failed: {error}");
            return;
        }
    };
    let mut last_printed = String::new();
    loop {
        let status = attempt.status().await;
        match status {
            HarnessLoginStatus::Pending => {}
            HarnessLoginStatus::AwaitingUser { url, code, message } => {
                let rendered = format!(
                    "Login: {} {}",
                    url.unwrap_or_default(),
                    code.unwrap_or(message)
                );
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
