use std::io::Write;

use acpc_core::orchestration::{OrchestrationConfig, TurnRequest, orchestrate_turn};
use acpc_core::{LocalEventStore, Session};
use acpc_protocol::events::Event;
use serde_json::Value;
use uuid::Uuid;

use rust_i18n::t;

use crate::strings::cli;
use crate::terminal_text::TerminalText;

pub async fn prompt(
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
    let posture_summary = posture_summary(&posture);
    eprintln!(
        "{}",
        t!(cli::POSTURE_SUMMARY_LINE, summary = posture_summary)
    );
    if posture.allow_all {
        eprintln!("{}", t!(cli::POSTURE_ALLOW_ALL_WARNING));
    }
    let broker = acpc_core::approvals::DecisionBroker::new(store.clone(), logical_session_id)
        .with_posture(posture);
    session.set_mode("manual").await?;
    let cancellation = tokio_util::sync::CancellationToken::new();
    let _posture_supervisor = spawn_posture_supervisor(&broker, cancellation.clone());
    let tracker = PlainWorkerTracker;
    let mut terminal_text = TerminalText::default();
    let result = orchestrate_turn(
        session,
        TurnRequest {
            config,
            text,
            root_scope: &root_scope,
            broker: Some(broker.clone()),
            cancellation: cancellation.clone(),
        },
        async |update| -> anyhow::Result<()> {
            let lead_scoped = update
                .update
                .get("tier")
                .and_then(Value::as_str)
                .map(|tier| tier == "lead")
                .unwrap_or(update.session_id == root_scope);
            let rendered = if lead_scoped {
                let text = terminal_text.push(&update.update);
                (!text.is_empty()).then_some(text)
            } else {
                crate::orchestration_output::stream_text(&update.update)
                    .filter(|chunk| !chunk.is_empty())
                    .map(|chunk| {
                        let scope = &update.session_id;
                        let short = &scope[..scope.len().min(8)];
                        format!("[{short}] {chunk}")
                    })
            };
            let card = tracker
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
                eprintln!("{card}");
            }
            if let Some(text) = rendered {
                if lead_scoped {
                    print!("{text}");
                    let _ = std::io::stdout().flush();
                } else {
                    eprint!("{text}");
                    let _ = std::io::stderr().flush();
                }
            }
            Ok(())
        },
    )
    .await;
    let recorded = match &result {
        Ok(()) => {
            store
                .append(logical_session_id, Event::PromptFinished { turn_id: None })
                .await
        }
        Err(error) => {
            store
                .append(
                    logical_session_id,
                    Event::PromptFailed {
                        turn_id: None,
                        reason: Some(error.to_string()),
                    },
                )
                .await
        }
    };
    if result.is_ok() {
        recorded?;
    } else {
        let _ = recorded;
    }
    result
}

#[derive(Clone)]
pub struct PlainWorkerTracker;

impl PlainWorkerTracker {
    pub fn note(&self, update: &Value) -> Option<String> {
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
        let suffix = stop_reason
            .map(|reason| t!(cli::WORKER_STOP_REASON_SUFFIX, reason = reason).into_owned())
            .unwrap_or_default();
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

pub fn stream_text(update: &Value) -> Option<String> {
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
        .map(|reason| t!(cli::WORKER_STOP_REASON_SUFFIX, reason = reason).into_owned())
        .unwrap_or_default();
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

pub(crate) fn posture_summary(posture: &acpc_core::approvals::HeadlessPosture) -> String {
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
                    eprintln!("{}", t!(cli::POSTURE_DENIED_LINE, title = title));
                    if denials >= acpc_core::approvals::posture::CIRCUIT_BREAKER_DENIAL_LIMIT
                        && !cancellation.is_cancelled()
                    {
                        eprintln!("{}", t!(cli::POSTURE_CIRCUIT_BREAKER, denials = denials));
                        cancellation.cancel();
                    }
                }
                Event::ElicitationRequested { card } => {
                    eprintln!("{}", acpc_core::approvals::posture::headless_form_denied());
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
