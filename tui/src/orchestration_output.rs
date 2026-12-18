use std::io::Write;

use acpc_core::orchestration::{OrchestrationConfig, orchestrate_turn};
use acpc_core::{LocalEventStore, Session};
use acpc_protocol::events::Event;
use serde_json::Value;
use uuid::Uuid;

use crate::terminal_text::TerminalText;

pub async fn prompt(
    session: &mut Session,
    store: &LocalEventStore,
    logical_session_id: Uuid,
    text: &str,
    config: OrchestrationConfig<'_>,
) -> anyhow::Result<()> {
    store
        .append(
            logical_session_id,
            Event::PromptSubmitted {
                text: text.to_owned(),
                turn_id: None,
            },
        )
        .await?;
    let root_scope = logical_session_id.to_string();
    let broker = acpc_core::approvals::DecisionBroker::new(store.clone(), logical_session_id);
    if let Ok(settings) = store.load_settings().await {
        let saved = settings.approval_mode.trim();
        let unattended_default = settings.allow_automated_workers
            && (saved.is_empty() || saved.eq_ignore_ascii_case("manual"));
        let effective = if unattended_default { "auto" } else { saved };
        if !effective.is_empty() {
            broker
                .set_policy(acpc_protocol::approval_mode::classify_mode_id(effective))
                .await;
            if unattended_default {
                eprintln!(
                    "Non-interactive policy: auto (manual cannot prompt without a terminal;                      human-only decisions will be reported and denied)"
                );
            }
        }
    }
    let _blocked_reporter = spawn_blocked_reporter(&broker);
    let tracker = PlainWorkerTracker::default();
    let mut terminal_text = TerminalText::default();
    let result = orchestrate_turn(
        session,
        config,
        text,
        &root_scope,
        Some(broker.clone()),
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

#[derive(Clone, Default)]
pub struct PlainWorkerTracker {
    rows: std::sync::Arc<std::sync::Mutex<std::collections::BTreeMap<String, PlainWorkerRow>>>,
}

#[derive(Clone)]
struct PlainWorkerRow {
    title: String,
    state: String,
    stop_reason: Option<String>,
}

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
            return Some(format!("{title} report: {}", first_line(text)));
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
        let key = update
            .get("state")
            .and_then(|state| state.get("handle"))
            .and_then(Value::as_str)
            .map(str::to_owned)
            .unwrap_or_else(|| title.clone());
        if let Ok(mut rows) = self.rows.lock() {
            rows.insert(
                key,
                PlainWorkerRow {
                    title: title.clone(),
                    state: state.clone(),
                    stop_reason: stop_reason.clone(),
                },
            );
        }
        let suffix = stop_reason
            .map(|reason| format!(" ({reason})"))
            .unwrap_or_default();
        Some(format!("Subagent {title}: {state}{suffix}"))
    }

    pub fn listing(&self) -> String {
        let Ok(rows) = self.rows.lock() else {
            return "worker state unavailable".to_owned();
        };
        if rows.is_empty() {
            return "No workers have run in this session.".to_owned();
        }
        let mut out = String::from("Workers:\n");
        for row in rows.values() {
            let reason = row
                .stop_reason
                .as_deref()
                .map(|reason| format!(" ({reason})"))
                .unwrap_or_default();
            out.push_str(&format!("  {} · {}{}\n", row.title, row.state, reason));
        }
        out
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
        .map(|reason| format!(" ({reason})"))
        .unwrap_or_default();
    Some(format!("Subagent {title}: {state}{stop_reason}"))
}

fn first_line(text: &str) -> &str {
    text.lines().next().unwrap_or("").trim()
}

fn spawn_blocked_reporter(
    broker: &acpc_core::approvals::DecisionBroker,
) -> tokio::task::JoinHandle<()> {
    let broker = broker.clone();
    let mut events = broker.subscribe();
    tokio::spawn(async move {
        loop {
            let event = match events.recv().await {
                Ok(event) => event,
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
            };
            match event.event {
                Event::PermissionRequested { card } => {
                    eprintln!(
                        "Blocked: '{}' requires a human decision unavailable in non-interactive mode; cancelling.",
                        card.title
                    );
                    let _ = broker
                        .resolve(
                            card.decision_id,
                            acpc_protocol::approvals::PermissionDecision::Cancel,
                        )
                        .await;
                }
                Event::ElicitationRequested { card } => {
                    eprintln!(
                        "Blocked: a form requires human input unavailable in non-interactive mode; cancelling."
                    );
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
