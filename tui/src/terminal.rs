use std::io::Write;
use std::time::Duration;

use acpc_core::approvals::DecisionBroker;
use acpc_core::handoff::{HandoffSource, prepare_switch};
use acpc_core::harness_login::HarnessLoginAttempt;
use acpc_core::orchestration::{OrchestrationConfig, OrchestrationSession};
use acpc_core::registry::Harness;
use acpc_core::turn_queue::{TurnOutcome, TurnQueue};
use acpc_core::{LocalEventStore, Session};
use acpc_protocol::capabilities::{HarnessLoginStatus, ResearchDepth, format_research_command};
use acpc_protocol::events::Event;
use acpc_protocol::remote_work::BridgeServerMessage;
use serde_json::json;
use uuid::Uuid;

use crate::remote_bridge::{
    BridgeCommand, BridgeRegistration, LiveBridge, error_payload, reply_bridge, start_bridge,
};
use crate::terminal_input::TerminalInput;
use crate::terminal_session::TerminalSessionContext;
use crate::terminal_text::TerminalText;
use crate::{orchestration_output, session_output, terminal_approvals, tui_app};

pub async fn run(
    session: &mut Session,
    store: &LocalEventStore,
    logical_session_id: Uuid,
    prompt: Option<String>,
    orchestration: Option<(&str, Option<&str>)>,
    context: &mut TerminalSessionContext<'_>,
) -> anyhow::Result<()> {
    if let Some(prompt) = prompt {
        if let Some((worker, middle)) = orchestration {
            let registry = context.registry.snapshot().await;
            return orchestration_output::prompt(
                session,
                store,
                logical_session_id,
                &prompt,
                OrchestrationConfig {
                    registry: registry.as_ref(),
                    local_cwd: context.local_cwd,
                    middle,
                    worker,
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

    if tui_app::should_use_fullscreen(context.plain) {
        return tui_app::run_fullscreen(session, store, logical_session_id, orchestration, context)
            .await;
    }

    let mut bridge = open_plain_bridge(session, store, logical_session_id, context).await;
    let mut lines = TerminalInput::new()?;
    let mut broker = DecisionBroker::new((*store).clone(), logical_session_id);
    let queue = TurnQueue::new((*store).clone(), logical_session_id);
    let mut orch_session = OrchestrationSession::default();
    let mut deferred = None::<String>;
    let outcome = loop {
        if let Some(turn) = queue.begin_next().await? {
            if let Some((worker, middle)) = orchestration {
                let registry = context.registry.snapshot().await;
                let update_store = store.clone();
                let mut text = TerminalText::default();
                let result = orch_session
                    .run_turn(
                        session,
                        OrchestrationConfig {
                            registry: registry.as_ref(),
                            local_cwd: context.local_cwd,
                            middle,
                            worker,
                        },
                        &turn.text,
                        async move |event| {
                            if event.session_id == "root"
                                || event.update.get("sessionUpdate").and_then(|v| v.as_str())
                                    == Some("agent_message_chunk")
                            {
                                display_text(&text.push(&event.update));
                            }
                            update_store
                                .append(
                                    logical_session_id,
                                    Event::OrchestrationUpdate {
                                        session_id: event.session_id,
                                        update: event.update,
                                    },
                                )
                                .await?;
                            Ok(())
                        },
                    )
                    .await;
                let turn_outcome = if result.is_ok() {
                    TurnOutcome::Finished
                } else {
                    TurnOutcome::Failed
                };
                queue.finish(turn.id, turn_outcome).await?;
                if let Err(error) = result {
                    let _ = queue.discard_waiting().await;
                    break Err(error);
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
            handle_switch(
                session,
                store,
                logical_session_id,
                context,
                &command,
                &mut broker,
            )
            .await;
            continue;
        }
        enum IdleInput {
            RemoteClosed,
            Line(Option<String>),
            Bridge(BridgeCommand),
        }
        let next = tokio::select! {
            biased;
            _ = session.wait_remote_closed() => IdleInput::RemoteClosed,
            Some(cmd) = recv_bridge(&mut bridge) => IdleInput::Bridge(cmd),
            line = lines.next_line() => IdleInput::Line(line?),
        };
        match next {
            IdleInput::RemoteClosed => {
                let binding = store.latest_binding(logical_session_id).await?;
                anyhow::ensure!(
                    binding.native_session_id == session.native_id
                        && binding.harness_id.as_str() == context.current_harness.as_str(),
                    "native session binding changed"
                );
                eprintln!("Remote harness disconnected; reconnecting");
                let recovered = session.recover_remote(&binding.cwd).await?;
                std::mem::replace(session, recovered).shutdown().await;
                eprintln!("Remote harness reconnected");
            }
            IdleInput::Bridge(cmd) => {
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
            }
            IdleInput::Line(None) => break Ok(()),
            IdleInput::Line(Some(line)) => {
                if line.trim().is_empty() {
                    continue;
                }
                if line == "/quit" {
                    break Ok(());
                }
                if line.starts_with("/switch ") {
                    handle_switch(
                        session,
                        store,
                        logical_session_id,
                        context,
                        &line,
                        &mut broker,
                    )
                    .await;
                    continue;
                }
                if line == "/model" || line.starts_with("/model ") {
                    handle_model_command(session, line.strip_prefix("/model").unwrap_or("").trim())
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
                    handle_login_command(context).await;
                    continue;
                }
                if line.starts_with('/') {
                    eprintln!(
                        "Use plain text for a prompt, /cancel-turn, /switch <harness>, /model [query], /research [depth] <topic>, /login, or /quit."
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

async fn handle_model_command(session: &mut Session, arg: &str) {
    if arg.is_empty() {
        let search = session.controls().search_models("");
        eprintln!(
            "{} ({} available)",
            search.guidance.unwrap_or_default(),
            search.total_available
        );
        return;
    }
    if session
        .controls()
        .models
        .iter()
        .any(|model| model.id == arg)
    {
        match session.set_model(arg).await {
            Ok(()) => eprintln!("Model: {arg}"),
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

async fn handle_login_command(context: &TerminalSessionContext<'_>) {
    let registry = context.registry.snapshot().await;
    let Ok(harness) = registry.harness(context.current_harness.as_str()) else {
        eprintln!("Login failed: unknown harness");
        return;
    };
    let (Some(config), Some(env)) = (harness.login(), harness.env()) else {
        eprintln!("Current harness has no configured login command.");
        return;
    };
    let attempt = match HarnessLoginAttempt::start(config, env) {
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
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}

async fn open_plain_bridge(
    session: &Session,
    store: &LocalEventStore,
    logical_session_id: Uuid,
    context: &TerminalSessionContext<'_>,
) -> Option<LiveBridge> {
    let host_origin = context.bridge_host.clone()?;
    let bearer_token = context.bridge_token.clone()?;
    let registration = BridgeRegistration {
        host_origin,
        bearer_token,
        logical_session_id,
        title: format!("TUI {}", context.current_harness),
        harness: context.current_harness.clone(),
        cwd: context.local_cwd.display().to_string(),
        controls: session.controls().clone(),
    };
    match start_bridge(registration, (*store).clone()).await {
        Ok(bridge) => {
            eprintln!("Bridge: connected");
            Some(bridge)
        }
        Err(error) => {
            eprintln!("Bridge failed: {error}");
            None
        }
    }
}

async fn recv_bridge(bridge: &mut Option<LiveBridge>) -> Option<BridgeCommand> {
    match bridge {
        Some(active) => active.commands.recv().await,
        None => std::future::pending().await,
    }
}

async fn handle_plain_bridge_command(
    cmd: BridgeCommand,
    session: &mut Session,
    store: &LocalEventStore,
    logical_session_id: Uuid,
    queue: &TurnQueue,
    broker: &mut DecisionBroker,
    context: &mut TerminalSessionContext<'_>,
) {
    match cmd.message {
        BridgeServerMessage::SubmitPrompt { request_id, text } => match queue.submit(text).await {
            Ok(turn_id) => {
                reply_bridge(&cmd.reply, request_id, true, json!({"turn_id": turn_id})).await
            }
            Err(error) => {
                reply_bridge(
                    &cmd.reply,
                    request_id,
                    false,
                    error_payload(&error.to_string()),
                )
                .await
            }
        },
        BridgeServerMessage::CancelTurn {
            request_id,
            turn_id,
        } => {
            let requested = queue.cancel_active(turn_id).await.unwrap_or(false);
            reply_bridge(
                &cmd.reply,
                request_id,
                true,
                json!({"requested": requested}),
            )
            .await;
        }
        BridgeServerMessage::ResolvePermission {
            request_id,
            decision_id,
            decision,
        } => match broker.resolve(decision_id, decision).await {
            Ok(status) => {
                reply_bridge(&cmd.reply, request_id, true, json!({"status": status})).await
            }
            Err(error) => {
                reply_bridge(
                    &cmd.reply,
                    request_id,
                    false,
                    error_payload(&error.to_string()),
                )
                .await
            }
        },
        BridgeServerMessage::ResolveForm {
            request_id,
            decision_id,
            decision,
        } => match broker.resolve_form(decision_id, decision).await {
            Ok(status) => {
                reply_bridge(&cmd.reply, request_id, true, json!({"status": status})).await
            }
            Err(error) => {
                reply_bridge(
                    &cmd.reply,
                    request_id,
                    false,
                    error_payload(&error.to_string()),
                )
                .await
            }
        },
        BridgeServerMessage::SwitchHarness {
            request_id,
            harness,
        } => {
            handle_switch(
                session,
                store,
                logical_session_id,
                context,
                &format!("/switch {harness}"),
                broker,
            )
            .await;
            let ok = context.current_harness.as_str() == harness.as_str();
            reply_bridge(
                &cmd.reply,
                request_id,
                ok,
                json!({"harness": context.current_harness.as_str()}),
            )
            .await;
        }
        BridgeServerMessage::SetModel {
            request_id,
            model_id,
        } => match session.set_model(&model_id).await {
            Ok(()) => reply_bridge(&cmd.reply, request_id, true, json!({"model": model_id})).await,
            Err(error) => {
                reply_bridge(
                    &cmd.reply,
                    request_id,
                    false,
                    error_payload(&error.to_string()),
                )
                .await
            }
        },
        BridgeServerMessage::Registered { .. } | BridgeServerMessage::Close => {}
    }
}

async fn handle_switch(
    session: &mut Session,
    store: &LocalEventStore,
    logical_session_id: Uuid,
    context: &mut TerminalSessionContext<'_>,
    command: &str,
    broker: &mut DecisionBroker,
) {
    let Some(next) = command.strip_prefix("/switch ") else {
        eprintln!("Switch failed: invalid harness");
        return;
    };
    let next = next.trim();
    if next.is_empty()
        || next == context.current_harness.as_str()
        || next.chars().any(char::is_control)
    {
        eprintln!("Switch failed: invalid harness");
        return;
    }
    let registry = match context.registry.refresh().await {
        Ok(registry) => registry,
        Err(error) => {
            eprintln!("Switch failed: {error}");
            return;
        }
    };
    match prepare_switch(
        store,
        logical_session_id,
        registry.as_ref(),
        context.local_cwd,
        HandoffSource {
            harness_id: context.current_harness.as_str(),
            is_local: context.current_is_local,
        },
        next,
    )
    .await
    {
        Ok(target) => {
            let old = std::mem::replace(session, target);
            old.shutdown().await;
            *context.current_harness = next.to_owned();
            context.current_is_local = matches!(registry.harness(next), Ok(Harness::Stdio { .. }));
            *broker = DecisionBroker::new((*store).clone(), logical_session_id);
            eprintln!("Harness: {next}");
        }
        Err(error) => eprintln!("Switch failed: {error}"),
    }
}

fn display_text(text: &str) {
    if !text.is_empty() {
        print!("{text}");
        let _ = std::io::stdout().flush();
    }
}
