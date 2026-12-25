use acpc_core::orchestration::{
    OrchestrationConfig, OrchestrationUpdate, TurnRequest, orchestrate_turn,
};
use acpc_core::{LocalEventStore, Session};
use acpc_protocol::approval_mode::ApprovalPolicy;
use acpc_protocol::events::Event;
use serde_json::Value;
use uuid::Uuid;

use rust_i18n::t;

use super::session_output::record_prompt_outcome;
use super::terminal::display_text;
use crate::cli::terminal_output::{write_stderr_line, write_stderr_text};
use crate::strings::cli;
use crate::terminal_text::TerminalText;

pub(crate) async fn prompt(
    session: &mut Session,
    store: &LocalEventStore,
    logical_session_id: Uuid,
    text: &str,
    config: OrchestrationConfig<'_>,
    posture: acpc_core::approvals::HeadlessPosture,
) -> anyhow::Result<()> {
    store
        .append(
            logical_session_id,
            Event::PromptSubmitted {
                text: text.to_owned(),
                turn_id: None,
                source_turn_id: None,
                steered: false,
            },
        )
        .await?;
    let root_scope = logical_session_id.to_string();
    announce_posture(&posture);
    let broker = acpc_core::approvals::DecisionBroker::new(store.clone(), logical_session_id)
        .with_posture(posture);
    enter_manual_mode(session).await?;
    let cancellation = tokio_util::sync::CancellationToken::new();
    let _posture_supervisor = spawn_posture_supervisor(&broker, cancellation.clone());
    let mut terminal_text = TerminalText::default();
    let result = Box::pin(orchestrate_turn(
        session,
        TurnRequest {
            config,
            text,
            root_scope: &root_scope,
            broker: Some(broker.clone()),
            cancellation: cancellation.clone(),
        },
        async |update| -> anyhow::Result<()> {
            record_and_show(
                store,
                logical_session_id,
                update,
                &root_scope,
                &mut terminal_text,
            )
            .await
        },
    ))
    .await;
    let recorded = record_prompt_outcome(store, logical_session_id, &result).await;
    if result.is_ok() {
        recorded?;
    }
    result
}

async fn record_and_show(
    store: &LocalEventStore,
    logical_session_id: Uuid,
    update: OrchestrationUpdate,
    root_scope: &str,
    terminal_text: &mut TerminalText,
) -> anyhow::Result<()> {
    let lead_scoped = is_lead_update(&update, root_scope);
    let rendered = if lead_scoped {
        Some(terminal_text.push(&update.update))
    } else {
        stream_text(&update.update)
            .filter(|chunk| !chunk.is_empty())
            .map(|chunk| worker_text_line(&update.session_id, &chunk))
    };
    let card = PlainWorkerTracker
        .note(&update.update)
        .or_else(|| subagent_card(&update.update));
    store
        .append(
            logical_session_id,
            Event::OrchestrationUpdate {
                session_id: update.session_id,
                update: update.update,
            },
        )
        .await?;
    if let Some(card) = card {
        write_stderr_line(card);
    }
    match rendered {
        Some(text) if lead_scoped => display_text(&text)?,
        Some(text) => write_stderr_text(text),
        None => {}
    }
    Ok(())
}

pub(super) fn is_lead_update(update: &OrchestrationUpdate, root_scope: &str) -> bool {
    update
        .update
        .get("tier")
        .and_then(Value::as_str)
        .map_or(update.session_id == root_scope, |tier| tier == "lead")
}

pub(super) fn worker_text_line(session_id: &str, chunk: &str) -> String {
    let short = session_id.get(..8).unwrap_or(session_id);
    format!("[{short}] {chunk}")
}

#[derive(Clone)]
pub(crate) struct PlainWorkerTracker;

impl PlainWorkerTracker {
    pub(crate) fn note(&self, update: &Value) -> Option<String> {
        if update.get("sessionUpdate").and_then(Value::as_str) == Some("session_message") {
            let sender = update.get("senderSessionId").and_then(Value::as_str)?;
            let parent = update
                .get("parent_session_id")
                .and_then(Value::as_str)
                .unwrap_or("");
            if sender == parent {
                return None;
            }
            let text = update
                .get("content")
                .and_then(Value::as_array)
                .and_then(|parts| parts.first())
                .and_then(|part| part.get("text"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            if text.is_empty() {
                return None;
            }
            let title = update
                .get("title")
                .and_then(Value::as_str)
                .unwrap_or("worker");
            return Some(
                t!(
                    cli::WORKER_REPORT_LINE,
                    title = title,
                    text = first_line(text)
                )
                .into_owned(),
            );
        }
        if update.get("sessionUpdate").and_then(Value::as_str) != Some("subagent_update") {
            return None;
        }
        let title = update.get("title").and_then(Value::as_str)?.to_owned();
        let snapshot = update.get("state")?;
        let state = snapshot.get("state").and_then(Value::as_str)?.to_owned();
        let stop_reason = snapshot
            .get("stopReason")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let suffix = stop_reason.map_or_default(|reason| {
            t!(cli::WORKER_STOP_REASON_SUFFIX, reason = reason).into_owned()
        });
        Some(
            t!(
                cli::WORKER_SUBAGENT_LINE,
                title = title,
                state = state,
                suffix = suffix
            )
            .into_owned(),
        )
    }
}

pub(crate) fn stream_text(update: &Value) -> Option<String> {
    let kind = update.get("sessionUpdate").and_then(Value::as_str)?;
    if !matches!(
        kind,
        "agent_message_chunk" | "agent_message" | "agent_thought_chunk" | "agent_thought"
    ) {
        return None;
    }
    let content = update.get("content")?;
    if let Some(text) = content.get("text").and_then(Value::as_str) {
        return Some(text.to_owned());
    }
    let items = content.as_array()?;
    let mut text = String::new();
    for item in items {
        if let Some(part) = item.get("text").and_then(Value::as_str) {
            text.push_str(part);
        }
    }
    (!text.is_empty()).then_some(text)
}

fn subagent_card(update: &Value) -> Option<String> {
    if update.get("sessionUpdate").and_then(Value::as_str) != Some("subagent_update") {
        return None;
    }
    let title = update.get("title").and_then(Value::as_str)?;
    let snapshot = update.get("state")?;
    let state = snapshot.get("state").and_then(Value::as_str)?;
    let stop_reason = snapshot
        .get("stopReason")
        .and_then(Value::as_str)
        .map_or_default(|reason| t!(cli::WORKER_STOP_REASON_SUFFIX, reason = reason).into_owned());
    Some(
        t!(
            cli::WORKER_SUBAGENT_LINE,
            title = title,
            state = state,
            suffix = stop_reason
        )
        .into_owned(),
    )
}

fn first_line(text: &str) -> &str {
    text.lines().next().unwrap_or("").trim()
}

pub(crate) fn announce_posture(posture: &acpc_core::approvals::HeadlessPosture) {
    write_stderr_line(t!(
        cli::POSTURE_SUMMARY_LINE,
        summary = posture_summary(posture)
    ));
    if posture.allow_all {
        write_stderr_line(t!(cli::POSTURE_ALLOW_ALL_WARNING));
    }
}

pub(crate) async fn enter_manual_mode(session: &mut Session) -> anyhow::Result<()> {
    let mode = session.set_mode(ApprovalPolicy::Manual.as_str()).await?;
    if session.controls().classify_mode(&mode) != ApprovalPolicy::Manual {
        write_stderr_line(t!(cli::POSTURE_MODE_NOT_ENFORCED, mode = mode));
    }
    Ok(())
}

fn posture_summary(posture: &acpc_core::approvals::HeadlessPosture) -> String {
    if posture.allow_all {
        return t!(cli::POSTURE_UNRESTRICTED).into_owned();
    }
    let mut parts = vec![t!(cli::POSTURE_READ_ONLY).into_owned()];
    if posture.allow_write {
        parts.push(t!(cli::POSTURE_WORKSPACE_WRITES).into_owned());
    }
    if !posture.exec_rules.is_empty() {
        let rules = posture
            .exec_rules
            .iter()
            .map(|rule| match &rule.subcommands {
                Some(subcommands) => format!("{}:{}", rule.executable, subcommands.join(",")),
                None => rule.executable.clone(),
            })
            .collect::<Vec<_>>()
            .join(" ");
        parts.push(t!(cli::POSTURE_EXEC_GRANTS, rules = rules).into_owned());
    }
    parts.join(" + ")
}

pub(crate) fn spawn_posture_supervisor(
    broker: &acpc_core::approvals::DecisionBroker,
    cancellation: tokio_util::sync::CancellationToken,
) -> tokio::task::JoinHandle<()> {
    let broker = broker.clone();
    let mut events = broker.subscribe();
    tokio::spawn(async move {
        let mut titles = std::collections::HashMap::new();
        let mut denials = 0usize;
        loop {
            let event = match events.recv().await {
                Ok(event) => event,
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
            };
            match event.event {
                Event::PermissionRequested { card } => {
                    titles.insert(card.decision_id, card.title);
                }
                Event::PermissionResolved {
                    decision_id,
                    decision,
                } => {
                    if decision != acpc_protocol::approvals::PermissionDecision::Deny {
                        continue;
                    }
                    denials += 1;
                    let title = titles.remove(&decision_id).unwrap_or_else(|| {
                        t!(cli::POSTURE_PERMISSION_REQUEST_FALLBACK).into_owned()
                    });
                    write_stderr_line(t!(cli::POSTURE_DENIED_LINE, title = title));
                    if denials >= acpc_core::approvals::posture::CIRCUIT_BREAKER_DENIAL_LIMIT
                        && !cancellation.is_cancelled()
                    {
                        write_stderr_line(t!(cli::POSTURE_CIRCUIT_BREAKER, denials = denials));
                        cancellation.cancel();
                    }
                }
                Event::ElicitationRequested { card } => {
                    write_stderr_line(acpc_core::approvals::posture::headless_form_denied());
                    let _ = broker
                        .resolve_form(
                            card.decision_id,
                            acpc_protocol::elicitation::FormDecision::Cancel,
                        )
                        .await;
                }
                _ => {}
            }
        }
    })
}
