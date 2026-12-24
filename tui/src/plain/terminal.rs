use std::io::Write;

use acpc_core::approvals::DecisionBroker;
use acpc_core::orchestration::{OrchestrationConfig, OrchestrationSession, TurnRequest};
use acpc_core::turn_queue::{TurnOutcome, TurnQueue};
use acpc_core::{LocalEventStore, Session};
use acpc_protocol::events::Event;
use rust_i18n::t;
use uuid::Uuid;

use super::control_commands::{
    handle_effort_command, handle_model_command, reset_orchestration_after_switch,
};
use crate::bridge::controller::handle_bridge_command;
use crate::remote_bridge::BridgeCommand;
use crate::strings::cli;
use crate::terminal_bridge_commands::{
    PlainBridgeFrontEnd, handle_switch, open_plain_bridge, recv_bridge,
};
use crate::terminal_commands::{
    handle_login_command, handle_tier_effort_command, handle_tier_model_command, split_tier_prefix,
};
use crate::terminal_input::TerminalInput;
use crate::terminal_session::TerminalSessionContext;
use crate::terminal_text::TerminalText;
use crate::{orchestration_output, session_output, terminal_approvals};

pub(crate) async fn run_plain_or_oneshot(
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
        session.set_mode("manual").await?;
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
            .set_policy(session.controls().classify_mode(mode))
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
                            TurnRequest {
                                config: OrchestrationConfig {
                                    registry: &registry,
                                    store,
                                    local_cwd: &context.local_cwd,
                                    active,
                                    approval_mode: active_mode.as_deref(),
                                },
                                text: &turn.text,
                                root_scope: &root_scope,
                                broker: Some(broker.clone()),
                                cancellation: turn.cancellation.clone(),
                            },
                            async move |event| {
                                let lead_scoped = event
                                    .update
                                    .get("tier")
                                    .and_then(serde_json::Value::as_str)
                                    .map_or(event.session_id == display_root, |tier| {
                                        tier == "lead"
                                    });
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
                break Err(anyhow::anyhow!(
                    t!(cli::PLAIN_SESSION_ENDED, error = format!("{error:#}")).to_string()
                ));
            }
            IdleInput::HarnessIdle(Ok(Some(update))) => {
                let _ = store
                    .append(logical_session_id, Event::AgentUpdate { update })
                    .await;
            }
            IdleInput::HarnessIdle(Ok(None)) => {}
            IdleInput::Bridge(cmd) => {
                let previous_harness = context.current_harness.clone();
                handle_bridge_command(
                    cmd,
                    &mut PlainBridgeFrontEnd {
                        session,
                        store,
                        logical_session_id,
                        queue: &queue,
                        broker: &mut broker,
                        context,
                    },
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
                            eprintln!("{}", t!(cli::PLAIN_EXPORT_FAILED, error = error));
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

fn display_text(text: &str) {
    if !text.is_empty() {
        print!("{text}");
        let _ = std::io::stdout().flush();
    }
}
