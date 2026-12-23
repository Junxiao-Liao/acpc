use std::io::Write;

use acpc_core::approvals::DecisionBroker;
use acpc_core::model_effort::{
    persist_remembered_thought_level, restore_remembered_thought_level_for_tier,
};
use acpc_core::orchestration::{OrchestrationConfig, OrchestrationSession};
use acpc_core::turn_queue::{TurnOutcome, TurnQueue};
use acpc_core::{LocalEventStore, Session};
use acpc_protocol::events::Event;
use rust_i18n::t;
use uuid::Uuid;

use crate::remote_bridge::BridgeCommand;
use crate::strings::cli;
use crate::terminal_bridge_commands::{
    handle_plain_bridge_command, handle_switch, open_plain_bridge, recv_bridge,
};
use crate::terminal_commands::{
    handle_login_command, handle_tier_effort_command, handle_tier_model_command, split_tier_prefix,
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
                    approval_mode: None,
                },
                context.headless_posture.clone(),
            )
            .await;
        }
        let broker = DecisionBroker::new(store.clone(), logical_session_id)
            .with_posture(context.headless_posture.clone());
        eprintln!(
            "{}",
            t!(
                cli::POSTURE_SUMMARY_LINE,
                summary = crate::orchestration_output::posture_summary(&context.headless_posture)
            )
        );
        if context.headless_posture.allow_all {
            eprintln!("{}", t!(cli::POSTURE_ALLOW_ALL_WARNING));
        }
        let _ = session.set_mode("manual").await;
        let mut text = TerminalText::default();
        return session_output::prompt(
            session,
            store,
            logical_session_id,
            &prompt,
            |update| display_text(&text.push(&update)),
            Some(&broker),
        )
        .await;
    }

    let mut bridge = open_plain_bridge(session, store, logical_session_id, context).await;
    let mut lines = TerminalInput::new()?;
    let mut broker = DecisionBroker::new(store.clone(), logical_session_id);
    let mut active_mode = session.approval_policy().map(str::to_owned).or_else(|| {
        session
            .controls()
            .mode_option()
            .and_then(|option| option.current_value_str().map(str::to_owned))
    });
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
                let tracker = context.workers.clone();
                let detail_full = context.detail_full.clone();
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
                                let scope_id = event.session_id.clone();
                                update_store
                                    .append(
                                        logical_session_id,
                                        Event::OrchestrationUpdate {
                                            session_id: event.session_id,
                                            update: event.update.clone(),
                                        },
                                    )
                                    .await?;
                                if let Some(card) = tracker.note(&event.update) {
                                    eprintln!("{card}");
                                }
                                if lead_scoped {
                                    display_text(&text.push(&event.update));
                                } else if detail_full.load(std::sync::atomic::Ordering::Relaxed)
                                    && let Some(chunk) =
                                        crate::orchestration_output::stream_text(&event.update)
                                {
                                    let scope = &scope_id;
                                    let short = &scope[..scope.len().min(8)];
                                    eprint!("[{short}] {chunk}");
                                    let _ = std::io::Write::flush(&mut std::io::stderr());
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
            HarnessIdle(anyhow::Result<Option<serde_json::Value>>),
        }
        let next = tokio::select! {
            biased;
            Some(cmd) = recv_bridge(&mut bridge) => IdleInput::Bridge(cmd),
            _ = tokio::signal::ctrl_c() => IdleInput::Interrupt,
            idle = session.receive_idle_update() => IdleInput::HarnessIdle(idle),
            line = lines.next_line() => IdleInput::Line(line?),
        };
        match next {
            IdleInput::Interrupt => break Ok(()),
            IdleInput::HarnessIdle(Err(error)) => {
                eprintln!(
                    "{}",
                    t!(cli::PLAIN_SESSION_ENDED, error = format!("{error:#}"))
                );
                break Err(error);
            }
            IdleInput::HarnessIdle(Ok(Some(update))) => {
                let _ = store
                    .append(logical_session_id, Event::AgentUpdate { update })
                    .await;
            }
            IdleInput::HarnessIdle(Ok(None)) => {}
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
                    let raw = line.strip_prefix("/model").unwrap_or("").trim();
                    let (tier, rest) = split_tier_prefix(raw);
                    if let Some(tier) = tier {
                        handle_tier_model_command(store, context, tier, rest).await;
                    } else {
                        handle_model_command(session, store, context, raw).await;
                    }
                    continue;
                }
                if line == "/effort" || line.starts_with("/effort ") {
                    let raw = line.strip_prefix("/effort").unwrap_or("").trim();
                    let (tier, rest) = split_tier_prefix(raw);
                    if let Some(tier) = tier {
                        handle_tier_effort_command(store, context, tier, rest).await;
                    } else {
                        handle_effort_command(session, store, logical_session_id, raw).await;
                    }
                    continue;
                }
                if line == "/detail" || line.starts_with("/detail ") {
                    let arg = line.strip_prefix("/detail").unwrap_or("").trim();
                    match arg {
                        "full" => {
                            context
                                .detail_full
                                .store(true, std::sync::atomic::Ordering::Relaxed);
                            eprintln!("{}", t!(cli::PLAIN_DETAIL_FULL));
                        }
                        "concise" | "" => {
                            context
                                .detail_full
                                .store(false, std::sync::atomic::Ordering::Relaxed);
                            eprintln!("{}", t!(cli::PLAIN_DETAIL_CONCISE));
                        }
                        other => {
                            eprintln!("{}", t!(cli::PLAIN_UNKNOWN_DETAIL_LEVEL, level = other));
                        }
                    }
                    continue;
                }
                if line == "/export" || line.starts_with("/export ") {
                    let arg = line.strip_prefix("/export").unwrap_or("").trim();
                    let relative = if arg.is_empty() {
                        format!("acpc-session-{}.md", &logical_session_id.to_string()[..8])
                    } else {
                        arg.to_owned()
                    };
                    match crate::terminal_export::export_plain_transcript(
                        store,
                        logical_session_id,
                        &relative,
                    )
                    .await
                    {
                        Ok(path) => eprintln!("{}", t!(cli::PLAIN_EXPORTED, path = path)),
                        Err(error) => {
                            eprintln!("{}", t!(cli::PLAIN_EXPORT_FAILED, error = error))
                        }
                    }
                    continue;
                }
                if line == "/login" {
                    handle_login_command(store, context).await;
                    continue;
                }
                if line.starts_with('/') {
                    eprintln!("{}", t!(cli::PLAIN_UNKNOWN_SLASH_HINT));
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
                "{}",
                t!(
                    cli::PLAIN_MODELS_SEARCH_SUMMARY,
                    guidance = search.guidance.unwrap_or_default(),
                    total = search.total_available
                )
            );
        } else {
            eprintln!(
                "{}",
                t!(cli::PLAIN_AVAILABLE_MODELS, total = search.total_available)
            );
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
                restore_remembered_thought_level_for_tier(
                    session,
                    store,
                    context.current_harness.as_str(),
                    Some(arg),
                    Some(acpc_protocol::orchestration::Tier::Lead),
                )
                .await;
                eprintln!("{}", t!(cli::PLAIN_MODEL_SET, model = arg));
            }
            Err(error) => eprintln!("{}", t!(cli::PLAIN_MODEL_UPDATE_FAILED, error = error)),
        }
        return;
    }
    let search = session.controls().search_models(arg);
    if search.matches.is_empty() {
        eprintln!("{}", t!(cli::PLAIN_NO_MATCHING_MODELS, query = arg));
    } else {
        for model in search.matches {
            eprintln!("  {}  {}", model.id, model.name);
        }
    }
}

async fn handle_effort_command(
    session: &mut Session,
    store: &LocalEventStore,
    logical_session_id: Uuid,
    arg: &str,
) {
    let Some(option) = session.controls().thought_level_option().cloned() else {
        eprintln!("{}", t!(cli::PLAIN_NO_EFFORT_LEVELS));
        return;
    };
    let Some(choices) = option.select_options() else {
        eprintln!("{}", t!(cli::PLAIN_NO_SELECTABLE_EFFORT_LEVELS));
        return;
    };
    if choices.is_empty() {
        eprintln!("{}", t!(cli::PLAIN_EFFORT_LEVELS_EMPTY));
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
                eprintln!(
                    "{}",
                    t!(cli::PLAIN_UNKNOWN_EFFORT, level = arg, valid = valid)
                );
                return;
            }
        }
    };
    match session.set_thought_level(&selected).await {
        Ok(()) => {
            persist_remembered_thought_level(session, store, logical_session_id, &selected).await;
            eprintln!("{}", t!(cli::PLAIN_EFFORT_SET, level = selected));
        }
        Err(error) => eprintln!("{}", t!(cli::PLAIN_EFFORT_FAILED, error = error)),
    }
}

fn display_text(text: &str) {
    if !text.is_empty() {
        print!("{text}");
        let _ = std::io::stdout().flush();
    }
}
