use std::io::Write;
use std::time::Duration;

use acpc_core::approvals::DecisionBroker;
use acpc_core::harness_login::HarnessLoginAttempt;
use acpc_core::model_effort::{persist_remembered_thought_level, restore_remembered_thought_level};
use acpc_core::orchestration::{OrchestrationConfig, OrchestrationSession};
use acpc_core::turn_queue::{TurnOutcome, TurnQueue};
use acpc_core::{LocalEventStore, Session};
use acpc_protocol::capabilities::{HarnessLoginStatus, ResearchDepth, format_research_command};
use acpc_protocol::events::Event;
use uuid::Uuid;

use crate::remote_bridge::BridgeCommand;
use crate::terminal_bridge_commands::{
    handle_plain_bridge_command, handle_switch, open_plain_bridge, recv_bridge,
};
use crate::terminal_input::TerminalInput;
use crate::terminal_session::TerminalSessionContext;
use crate::terminal_text::TerminalText;
use crate::{orchestration_output, session_output, terminal_approvals};

pub async fn run_plain_or_oneshot(
    session: &mut Session,
    store: &LocalEventStore,
    logical_session_id: Uuid,
    prompt: Option<String>,
    context: &mut TerminalSessionContext,
) -> anyhow::Result<()> {
    if let Some(prompt) = prompt {
        if let Some(active) = context.orchestration.as_ref() {
            let registry = store.load_registry().await?;
            let saved_mode = store
                .load_settings()
                .await
                .ok()
                .map(|settings| settings.approval_mode);
            return orchestration_output::prompt(
                session,
                store,
                logical_session_id,
                &prompt,
                OrchestrationConfig {
                    registry: &registry,
                    store,
                    local_cwd: &context.local_cwd,
                    active,
                    approval_mode: saved_mode.as_deref(),
                },
            )
            .await;
        }
        let mut text = TerminalText::default();
        return session_output::prompt(
            session,
            store,
            logical_session_id,
            &prompt,
            |update| display_text(&text.push(&update)),
            None,
        )
        .await;
    }

    let mut bridge = open_plain_bridge(session, store, logical_session_id, context).await;
    let mut lines = TerminalInput::new()?;
    let mut broker = DecisionBroker::new(store.clone(), logical_session_id);
    let mut active_mode = session
        .controls()
        .mode_option()
        .and_then(|option| option.current_value_str().map(str::to_owned));
    if active_mode.is_none()
        && let Ok(settings) = store.load_settings().await
        && !settings.approval_mode.trim().is_empty()
    {
        active_mode = Some(settings.approval_mode);
    }
    if let Some(mode) = active_mode.as_deref() {
        broker
            .set_policy(acpc_protocol::approval_mode::classify_mode_id(mode))
            .await;
    }
    let queue = TurnQueue::new(store.clone(), logical_session_id);
    let mut orch_session = OrchestrationSession::default();
    let mut deferred = None::<String>;
    let outcome = loop {
        if let Some(turn) = queue.begin_next().await? {
            if let Some(active) = context.orchestration.as_ref() {
                let registry = store.load_registry().await?;
                let update_store = store.clone();
                let mut text = TerminalText::default();
                let root_scope = logical_session_id.to_string();
                let display_root = root_scope.clone();
                let mut reset_orchestration = false;
                let prompt = async {
                    let result = orch_session
                        .run_turn(
                            session,
                            OrchestrationConfig {
                                registry: &registry,
                                store,
                                local_cwd: &context.local_cwd,
                                active,
                                approval_mode: active_mode.as_deref(),
                            },
                            &turn.text,
                            &root_scope,
                            Some(broker.clone()),
                            turn.cancellation.clone(),
                            async move |event| {
                                let lead_scoped = event
                                    .update
                                    .get("tier")
                                    .and_then(serde_json::Value::as_str)
                                    .map(|tier| tier == "lead")
                                    .unwrap_or(event.session_id == display_root);
                                update_store
                                    .append(
                                        logical_session_id,
                                        Event::OrchestrationUpdate {
                                            session_id: event.session_id,
                                            update: event.update.clone(),
                                        },
                                    )
                                    .await?;
                                if lead_scoped {
                                    display_text(&text.push(&event.update));
                                }
                                Ok(())
                            },
                        )
                        .await;
                    reset_orchestration = result.is_err();
                    match result {
                        Ok(()) => queue.finish(turn.id, TurnOutcome::Finished).await,
                        Err(_) if turn.cancellation.is_cancelled() => {
                            queue.finish(turn.id, TurnOutcome::Cancelled).await
                        }
                        Err(error) => {
                            let _ = queue.finish(turn.id, TurnOutcome::Failed).await;
                            Err(error)
                        }
                    }
                };
                let result = terminal_approvals::drive_queued_turn(
                    prompt,
                    &turn,
                    &mut lines,
                    terminal_approvals::TurnInput {
                        store,
                        logical_session_id,
                        queue: &queue,
                        broker: &broker,
                    },
                    deferred.is_some(),
                )
                .await;
                if reset_orchestration {
                    let old = std::mem::take(&mut orch_session);
                    old.shutdown().await;
                }
                match result {
                    Ok(command) => {
                        if let Some(command) = command {
                            deferred = Some(command);
                        }
                    }
                    Err(error) => {
                        let _ = queue.discard_waiting().await;
                        break Err(error);
                    }
                }
                continue;
            }
            let mut text = TerminalText::default();
            let result = terminal_approvals::run_queued_turn(
                session,
                &turn,
                &mut lines,
                terminal_approvals::TurnInput {
                    store,
                    logical_session_id,
                    queue: &queue,
                    broker: &broker,
                },
                deferred.is_some(),
                |update| display_text(&text.push(&update)),
            )
            .await;
            match result {
                Ok(command) => {
                    if let Some(command) = command {
                        deferred = Some(command);
                    }
                }
                Err(error) => {
                    let _ = queue.discard_waiting().await;
                    break Err(error);
                }
            }
            continue;
        }
        if let Some(command) = deferred.take() {
            if command == "/quit" {
                break Ok(());
            }
            let previous_harness = context.current_harness.clone();
            handle_switch(
                session,
                store,
                logical_session_id,
                context,
                &command,
                &mut broker,
            )
            .await;
            reset_orchestration_after_switch(&previous_harness, context, &mut orch_session).await;
            continue;
        }
        enum IdleInput {
            Line(Option<String>),
            Bridge(BridgeCommand),
            Interrupt,
        }
        let next = tokio::select! {
            biased;
            Some(cmd) = recv_bridge(&mut bridge) => IdleInput::Bridge(cmd),
            _ = tokio::signal::ctrl_c() => IdleInput::Interrupt,
            line = lines.next_line() => IdleInput::Line(line?),
        };
        match next {
            IdleInput::Interrupt => break Ok(()),
            IdleInput::Bridge(cmd) => {
                let previous_harness = context.current_harness.clone();
                handle_plain_bridge_command(
                    cmd,
                    session,
                    store,
                    logical_session_id,
                    &queue,
                    &mut broker,
                    context,
                )
                .await;
                reset_orchestration_after_switch(&previous_harness, context, &mut orch_session)
                    .await;
            }
            IdleInput::Line(None) => break Ok(()),
            IdleInput::Line(Some(line)) => {
                if line.trim().is_empty() {
                    continue;
                }
                if line == "/quit" || line == "/exit" {
                    break Ok(());
                }
                if line.starts_with("/switch ") {
                    let previous_harness = context.current_harness.clone();
                    handle_switch(
                        session,
                        store,
                        logical_session_id,
                        context,
                        &line,
                        &mut broker,
                    )
                    .await;
                    reset_orchestration_after_switch(&previous_harness, context, &mut orch_session)
                        .await;
                    continue;
                }
                if line == "/model" || line.starts_with("/model ") {
                    handle_model_command(
                        session,
                        store,
                        context,
                        line.strip_prefix("/model").unwrap_or("").trim(),
                    )
                    .await;
                    continue;
                }
                if line == "/mode" || line.starts_with("/mode ") {
                    handle_mode_command(
                        session,
                        store,
                        &broker,
                        &orch_session,
                        &mut active_mode,
                        line.strip_prefix("/mode").unwrap_or("").trim(),
                    )
                    .await;
                    continue;
                }
                if line == "/effort" || line.starts_with("/effort ") {
                    handle_effort_command(
                        session,
                        store,
                        logical_session_id,
                        line.strip_prefix("/effort").unwrap_or("").trim(),
                    )
                    .await;
                    continue;
                }
                if let Some(rest) = line.strip_prefix("/research ") {
                    let mut parts = rest.trim().splitn(2, ' ');
                    let formatted = match (parts.next(), parts.next()) {
                        (Some(first), Some(second)) if ResearchDepth::parse(first).is_some() => {
                            format_research_command(
                                ResearchDepth::parse(first).unwrap_or(ResearchDepth::Standard),
                                second,
                            )
                        }
                        _ => format_research_command(ResearchDepth::Standard, rest),
                    };
                    terminal_approvals::submit_interactive(&queue, formatted).await;
                    continue;
                }
                if line == "/login" {
                    handle_login_command(store, context).await;
                    continue;
                }
                if line.starts_with('/') {
                    eprintln!(
                        "Use plain text for a prompt, /cancel-turn, /switch <harness>, /model [query], /mode [id], /effort [level], /research [depth] <topic>, /login, or /quit."
                    );
                    continue;
                }
                terminal_approvals::submit_interactive(&queue, line).await;
            }
        }
    };
    if let Some(bridge) = bridge {
        bridge.cancel.cancel();
    }
    orch_session.shutdown().await;
    outcome
}

async fn reset_orchestration_after_switch(
    previous_harness: &str,
    context: &TerminalSessionContext,
    orch_session: &mut OrchestrationSession,
) {
    if context.current_harness != previous_harness {
        let old = std::mem::take(orch_session);
        old.shutdown().await;
    }
}

async fn handle_model_command(
    session: &mut Session,
    store: &LocalEventStore,
    context: &TerminalSessionContext,
    arg: &str,
) {
    if arg.is_empty() {
        let search = session.controls().search_models("");
        if search.matches.is_empty() {
            eprintln!(
                "{} ({} available)",
                search.guidance.unwrap_or_default(),
                search.total_available
            );
        } else {
            eprintln!("Available models ({}):", search.total_available);
            for model in search.matches {
                let marker =
                    if session.controls().current_model.as_deref() == Some(model.id.as_str()) {
                        "*"
                    } else {
                        " "
                    };
                eprintln!(" {marker} {}  {}", model.id, model.name);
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
                restore_remembered_thought_level(
                    session,
                    store,
                    context.current_harness.as_str(),
                    Some(arg),
                )
                .await;
                eprintln!("Model: {arg}");
            }
            Err(error) => eprintln!("Model update failed: {error}"),
        }
        return;
    }
    let search = session.controls().search_models(arg);
    if search.matches.is_empty() {
        eprintln!("No matching models for '{arg}'.");
    } else {
        for model in search.matches {
            eprintln!("  {}  {}", model.id, model.name);
        }
    }
}

async fn handle_mode_command(
    session: &mut Session,
    store: &LocalEventStore,
    broker: &DecisionBroker,
    orch_session: &OrchestrationSession,
    active_mode: &mut Option<String>,
    arg: &str,
) {
    let (choices, native) = session.controls().effective_mode_choices();
    let current = session
        .controls()
        .mode_option()
        .and_then(|option| option.current_value_str().map(str::to_owned))
        .or_else(|| active_mode.clone())
        .unwrap_or_else(|| "manual".to_owned());
    if arg.is_empty() {
        let kind = if native { "native ACP" } else { "client" };
        eprintln!("Available modes ({kind}):");
        for choice in choices {
            let marker = if choice.value.eq_ignore_ascii_case(&current) {
                "*"
            } else {
                " "
            };
            let desc = choice.description.as_deref().unwrap_or("");
            eprintln!(" {marker} {}  {}  {}", choice.value, choice.name, desc);
        }
        return;
    }
    let Some(resolved) =
        acpc_protocol::approval_mode::match_requested_mode(arg, &choices).map(str::to_owned)
    else {
        let valid = choices
            .iter()
            .map(|choice| choice.value.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        eprintln!("Unknown mode '{arg}'. Use one of: {valid}");
        return;
    };
    let result = if native {
        session.set_mode(&resolved).await
    } else {
        Ok(resolved.clone())
    };
    match result {
        Ok(applied) => {
            *active_mode = Some(applied.clone());
            broker
                .set_policy(acpc_protocol::approval_mode::classify_mode_id(&applied))
                .await;
            orch_session.set_mode(&applied).await;
            if let Ok(mut settings) = store.load_settings().await {
                settings.approval_mode = applied.clone();
                let _ = store.save_settings(&settings).await;
            }
            eprintln!("Mode: {applied}");
        }
        Err(error) => eprintln!("Mode update failed: {error}"),
    }
}

async fn handle_effort_command(
    session: &mut Session,
    store: &LocalEventStore,
    logical_session_id: Uuid,
    arg: &str,
) {
    let Some(option) = session.controls().thought_level_option().cloned() else {
        eprintln!("This harness does not advertise effort levels.");
        return;
    };
    let Some(choices) = option.select_options() else {
        eprintln!("This harness does not advertise selectable effort levels.");
        return;
    };
    if choices.is_empty() {
        eprintln!("No effort levels are advertised.");
        return;
    }
    let selected = if arg.is_empty() {
        let current = option.current_value_str().unwrap_or("");
        let index = choices
            .iter()
            .position(|choice| {
                choice.value.eq_ignore_ascii_case(current)
                    || choice.name.eq_ignore_ascii_case(current)
            })
            .unwrap_or(0);
        choices[(index + 1).min(choices.len() - 1)].value.clone()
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
                eprintln!("Unknown effort '{arg}'. Use one of: {valid}");
                return;
            }
        }
    };
    match session.set_thought_level(&selected).await {
        Ok(()) => {
            persist_remembered_thought_level(session, store, logical_session_id, &selected).await;
            eprintln!("Effort: {selected}");
        }
        Err(error) => eprintln!("Effort change failed: {error}"),
    }
}

async fn handle_login_command(store: &LocalEventStore, context: &TerminalSessionContext) {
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

fn display_text(text: &str) {
    if !text.is_empty() {
        print!("{text}");
        let _ = std::io::stdout().flush();
    }
}
