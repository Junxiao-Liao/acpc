use std::collections::HashMap;

use acpc_core::handoff::{MessageToSend, prompt_with_owed_context};
use acpc_core::orchestration::{
    OrchestrationConfig, OrchestrationUpdate, TurnRequest, orchestrate_turn, swarm_task,
};
use acpc_core::{LocalEventStore, Session};
use acpc_protocol::approval_mode::ApprovalPolicy;
use acpc_protocol::events::Event;
use acpc_protocol::orchestration::{BOARD_UPDATE, BoardPart, BoardUpdate};
use serde_json::Value;
use uuid::Uuid;

use rust_i18n::t;

use super::session_output::record_prompt_outcome;
use crate::cli::terminal_output::write_stderr_line;
use crate::notice_text::notice_of_update;
use crate::strings::cli;
use crate::terminal_text::TerminalText;
use crate::tui_app::board_summary::board_title;
use crate::worker_status::{WorkerStatus, waits_for};

pub(crate) async fn prompt(
    session: &mut Session,
    store: &LocalEventStore,
    logical_session_id: Uuid,
    text: &str,
    config: OrchestrationConfig<'_>,
    posture: acpc_core::approvals::HeadlessPosture,
) -> anyhow::Result<()> {
    let swarm = swarm_task(text, true)?;
    let message = MessageToSend {
        store,
        logical_session_id,
        turn_id: None,
        local_cwd: Some(config.local_cwd),
        text: swarm.as_deref().unwrap_or(text),
    };
    let told = Box::pin(prompt_with_owed_context(session, message)).await?;
    store
        .append(
            logical_session_id,
            Event::PromptSubmitted {
                text: text.to_owned(),
                turn_id: None,
                source_turn_id: None,
                steered: false,
                research: None,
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
    let mut workers = WorkerOutput::default();
    let result = Box::pin(orchestrate_turn(
        session,
        TurnRequest {
            config,
            text: &told,
            root_scope: &root_scope,
            broker: Some(broker.clone()),
            cancellation: cancellation.clone().into(),
            swarm: swarm.is_some(),
        },
        async |update| -> anyhow::Result<()> {
            record_and_show(
                store,
                logical_session_id,
                update,
                &root_scope,
                &mut terminal_text,
                &mut workers,
            )
            .await
        },
    ))
    .await;
    let _limit = store.give_up_waiting_soon();
    let result = result.and(store.finish_updates(logical_session_id).await);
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
    workers: &mut WorkerOutput,
) -> anyhow::Result<()> {
    store
        .enqueue_update(
            logical_session_id,
            Event::OrchestrationUpdate {
                session_id: update.session_id.clone(),
                update: update.update.clone(),
            },
        )
        .await?;
    let lead_scoped = is_lead_update(&update, root_scope);
    workers.show(&update, lead_scoped, true);
    if lead_scoped {
        terminal_text.show(&update.update)?;
    }
    Ok(())
}

#[derive(Default)]
pub(super) struct WorkerOutput {
    unfinished_lines: HashMap<String, UnfinishedLine>,
}

struct UnfinishedLine {
    message: String,
    text: String,
}

impl WorkerOutput {
    pub(super) fn show(&mut self, event: &OrchestrationUpdate, lead_scoped: bool, full: bool) {
        let update = &event.update;
        let name = worker_name(update);
        let text = stream_text(update).filter(|_| full && !lead_scoped);
        if let Some(text) = text {
            self.show_text(&event.session_id, name, &message_of(update), &text);
            return;
        }
        let warning = || worker_warning_line(update).filter(|_| !lead_scoped);
        let line = worker_line(update).or_else(warning);
        if line.is_some() || is_tool_call(update) {
            self.finish_line(worker_session(event), name);
        }
        if let Some(line) = line {
            write_stderr_line(line);
        }
    }

    fn show_text(&mut self, session_id: &str, name: &str, message: &str, text: &str) {
        let begun = match self.unfinished_lines.remove(session_id) {
            Some(line) if line.message == message => line.text,
            Some(line) => line.text + "\n",
            None => String::new(),
        };
        let written = begun + text;
        let (lines, rest) = written.rsplit_once('\n').unwrap_or(("", &written));
        write_worker_text(name, lines);
        let unfinished = UnfinishedLine {
            message: message.to_owned(),
            text: rest.to_owned(),
        };
        self.unfinished_lines
            .insert(session_id.to_owned(), unfinished);
    }

    fn finish_line(&mut self, session_id: &str, name: &str) {
        if let Some(line) = self.unfinished_lines.remove(session_id) {
            write_worker_text(name, &line.text);
        }
    }
}

fn write_worker_text(name: &str, text: &str) {
    for line in text.lines().filter(|line| !line.trim().is_empty()) {
        write_stderr_line(t!(cli::WORKER_TEXT_LINE, name = name, text = line));
    }
}

fn worker_session(event: &OrchestrationUpdate) -> &str {
    ["senderSessionId", "sessionId"]
        .into_iter()
        .find_map(|key| event.update.get(key).and_then(Value::as_str))
        .unwrap_or(&event.session_id)
}

fn message_of(update: &Value) -> String {
    let text_of = |field: &str| update.get(field).and_then(Value::as_str);
    let kind = text_of("sessionUpdate").unwrap_or_default();
    let id = text_of("messageId").unwrap_or_default();
    format!("{}:{id}", kind.trim_end_matches("_chunk"))
}

fn is_tool_call(update: &Value) -> bool {
    update.get("sessionUpdate").and_then(Value::as_str) == Some("tool_call")
}

pub(super) fn is_lead_update(update: &OrchestrationUpdate, root_scope: &str) -> bool {
    update
        .update
        .get("tier")
        .and_then(Value::as_str)
        .map_or(update.session_id == root_scope, |tier| tier == "lead")
}

pub(crate) fn worker_line(update: &Value) -> Option<String> {
    match update.get("sessionUpdate").and_then(Value::as_str)? {
        BOARD_UPDATE => board_opened_line(update),
        "session_message" => report_line(update),
        "subagent_update" => worker_state_line(update),
        _ => None,
    }
}

fn board_opened_line(update: &Value) -> Option<String> {
    let BoardUpdate { board, part } = BoardUpdate::from_update(update)?;
    (part == BoardPart::Opened)
        .then(|| t!(cli::BOARD_OPENED_LINE, name = board_title(&board)).into_owned())
}

fn worker_warning_line(update: &Value) -> Option<String> {
    let message = notice_of_update(update)?;
    let name = worker_name(update);
    Some(t!(cli::WORKER_WARNING_LINE, name = name, message = message).into_owned())
}

fn report_line(update: &Value) -> Option<String> {
    let text_of = |field: &str| update.get(field).and_then(Value::as_str);
    let sender = text_of("senderSessionId")?;
    let is_task = text_of("parent_session_id") == Some(sender);
    if is_task || text_of("terminalStopReason") == Some("cancelled") {
        return None;
    }
    let text = update
        .get("content")
        .and_then(Value::as_array)
        .and_then(|parts| parts.first())
        .and_then(|part| part.get("text"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())?;
    let name = worker_name(update);
    Some(
        t!(
            cli::WORKER_REPORT_LINE,
            name = name,
            text = first_line(text)
        )
        .into_owned(),
    )
}

pub(crate) fn worker_state_line(update: &Value) -> Option<String> {
    let name = worker_name(update);
    let snapshot = update.get("state")?;
    let state = snapshot.get("state").and_then(Value::as_str)?;
    let stop_reason = snapshot.get("stopReason").and_then(Value::as_str);
    let status = WorkerStatus::from_state(state, stop_reason);
    let detail = status
        .unusual_stop(stop_reason)
        .map(str::to_owned)
        .or_else(|| waits_for(snapshot))
        .map_or_default(|detail| format!(" · {detail}"));
    let state = format!("{}{detail}", status.label());
    Some(t!(cli::WORKER_STATE_LINE, name = name, state = state).into_owned())
}

fn worker_name(update: &Value) -> &str {
    ["worker_name", "title"]
        .into_iter()
        .find_map(|key| update.get(key).and_then(Value::as_str))
        .unwrap_or("worker")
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

fn first_line(text: &str) -> &str {
    text.lines().next().unwrap_or("").trim()
}

pub(crate) fn announce_posture(posture: &acpc_core::approvals::HeadlessPosture) {
    if posture.allow_all {
        write_stderr_line(t!(cli::POSTURE_EVERYTHING));
    } else {
        write_stderr_line(t!(
            cli::POSTURE_SUMMARY_LINE,
            summary = posture_summary(posture)
        ));
    }
}

pub(crate) async fn enter_manual_mode(session: &mut Session) -> anyhow::Result<()> {
    session.set_mode(ApprovalPolicy::Manual.as_str()).await?;
    if let Some(notice) = session.looser_mode_notice() {
        write_stderr_line(t!(cli::POSTURE_MODE_NOT_ENFORCED, notice = notice));
    }
    Ok(())
}

fn posture_summary(posture: &acpc_core::approvals::HeadlessPosture) -> String {
    let mut parts = vec![t!(cli::POSTURE_READ_ONLY).into_owned()];
    if posture.allow_write {
        parts.push(t!(cli::POSTURE_WORKSPACE_WRITES).into_owned());
    }
    if posture.allow_web {
        parts.push(t!(cli::POSTURE_WEB_READS).into_owned());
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
    parts.join(", ")
}

pub(crate) fn spawn_posture_supervisor(
    broker: &acpc_core::approvals::DecisionBroker,
    cancellation: tokio_util::sync::CancellationToken,
) -> tokio::task::JoinHandle<()> {
    let broker = broker.clone();
    let mut events = broker.subscribe();
    tokio::spawn(async move {
        let mut subjects = std::collections::HashMap::new();
        let mut denials = 0usize;
        loop {
            let event = match events.recv().await {
                Ok(event) => event,
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
            };
            match event.event {
                Event::PermissionRequested { card } => {
                    subjects.insert(card.decision_id, card.summary());
                }
                Event::PermissionResolved {
                    decision_id,
                    decision,
                    ..
                } => {
                    if decision != acpc_protocol::approvals::PermissionDecision::Deny {
                        continue;
                    }
                    denials += 1;
                    let title = subjects.remove(&decision_id).unwrap_or_else(|| {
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
