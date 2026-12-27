use std::collections::BTreeMap;

use acpc_protocol::events::{Event, NEXT_TURN_UPDATE, SessionEvent, merge_subagent_event};
use acpc_protocol::orchestration::RESEARCH_UPDATE;
use anyhow::ensure;
use serde_json::Value;
use uuid::Uuid;

const MAX_SPARSE_STATE: usize = 256;
const MAX_TERMINAL_SUBAGENTS: usize = 64;
const RESEARCH_PARTS: [&str; 5] = ["plan", "passage", "step", "report", "end"];

#[derive(Default)]
pub struct SparseState {
    events: BTreeMap<i64, SessionEvent>,
}

impl SparseState {
    pub(crate) fn from_events(events: Vec<SessionEvent>) -> anyhow::Result<Self> {
        let mut sparse = Self::default();
        for event in events {
            ensure!(
                sparse.events.insert(event.seq, event).is_none(),
                "checkpoint state has duplicate sequences"
            );
        }
        sparse.compact_terminal_subagents();
        Ok(sparse)
    }

    pub fn apply(&mut self, event: SessionEvent) {
        match &event.event {
            Event::HarnessBound { .. } => {
                self.events
                    .retain(|_, existing| !matches!(existing.event, Event::HarnessBound { .. }));
                self.events.insert(event.seq, event);
            }
            Event::PermissionRequested { .. } | Event::ElicitationRequested { .. } => {
                self.events.insert(event.seq, event);
            }
            Event::PermissionResolved { decision_id, .. }
            | Event::PermissionWithdrawn { decision_id } => {
                let decision_id = *decision_id;
                self.events.retain(|_, existing| match &existing.event {
                    Event::PermissionRequested { card } => card.decision_id != decision_id,
                    _ => true,
                });
            }
            Event::ElicitationResolved { decision_id, .. } => {
                let decision_id = *decision_id;
                self.events.retain(|_, existing| match &existing.event {
                    Event::ElicitationRequested { card } => card.decision_id != decision_id,
                    _ => true,
                });
            }
            Event::PromptQueued { .. } | Event::PromptCancelRequested { .. } => {
                self.events.insert(event.seq, event);
            }
            Event::PromptSubmitted {
                turn_id,
                source_turn_id,
                ..
            } => {
                let queued_turn_id = source_turn_id.or(*turn_id);
                self.events.retain(|_, existing| match &existing.event {
                    Event::PromptQueued {
                        turn_id: queued, ..
                    } => Some(*queued) != queued_turn_id,
                    _ => true,
                });
                self.events.insert(event.seq, event);
            }
            Event::QueuedPromptDiscarded { turn_id } => {
                let turn_id = *turn_id;
                self.events.retain(|_, existing| match &existing.event {
                    Event::PromptQueued {
                        turn_id: queued, ..
                    } => *queued != turn_id,
                    _ => true,
                });
            }
            Event::PromptCancelled { turn_id } => {
                let turn_id = *turn_id;
                self.events
                    .retain(|_, existing| event_turn_id(existing) != Some(turn_id));
            }
            Event::PromptFinished { turn_id } | Event::PromptFailed { turn_id, .. } => {
                let resolved = *turn_id;
                self.events.retain(|_, existing| match resolved {
                    Some(turn_id) => event_turn_id(existing) != Some(turn_id),
                    None => !matches!(
                        existing.event,
                        Event::PromptQueued { .. }
                            | Event::PromptSubmitted { .. }
                            | Event::PromptCancelRequested { .. }
                    ),
                });
            }
            Event::AgentUpdate { update } => {
                let update = update.clone();
                self.fold_update(event, &update, None);
            }
            Event::OrchestrationUpdate { session_id, update } => {
                let update = update.clone();
                let session_id = session_id.clone();
                self.fold_update(event, &update, Some(&session_id));
            }
            _ => {}
        }
        self.compact_terminal_subagents();
    }

    pub fn keep_latest(&mut self, limit: usize) {
        while self.events.len() > limit {
            self.events.pop_first();
        }
    }

    pub fn get(&self, seq: i64) -> Option<&SessionEvent> {
        self.events.get(&seq)
    }

    pub fn count(&self) -> usize {
        self.events.len()
    }

    pub fn events(&self) -> Vec<SessionEvent> {
        self.events.values().cloned().collect()
    }

    fn is_over_limit(&self) -> bool {
        let without_research = || {
            let events = self.events.values();
            events.filter(|event| research_key(event).is_none()).count()
        };
        self.events.len() > MAX_SPARSE_STATE && without_research() > MAX_SPARSE_STATE
    }

    fn compact_terminal_subagents(&mut self) {
        if !self.is_over_limit() {
            return;
        }
        let finished = self
            .events
            .iter()
            .filter(|(_, event)| terminal_subagent_event(event))
            .filter_map(|(seq, event)| worker_key(event).map(|(_, worker)| (*seq, worker)))
            .collect::<Vec<_>>();
        let excess = finished.len().saturating_sub(MAX_TERMINAL_SUBAGENTS);
        for (index, (seq, worker)) in finished.into_iter().enumerate() {
            if index >= excess && !self.is_over_limit() {
                break;
            }
            self.events.remove(&seq);
            self.events
                .retain(|_, existing| !is_usage_or_control_of(existing, &worker));
        }
    }

    fn fold_update(&mut self, event: SessionEvent, update: &Value, scope: Option<&String>) {
        match update.get("sessionUpdate").and_then(Value::as_str) {
            Some("usage_update") => {
                let scope = scope.cloned();
                self.events.retain(|_, existing| {
                    usage_scope(existing).is_none_or(|candidate| candidate != scope)
                });
                self.events.insert(event.seq, event);
            }
            Some("subagent_update") => {
                let worker = update
                    .get("sessionId")
                    .or_else(|| update.get("subagentId"))
                    .and_then(Value::as_str)
                    .unwrap_or_else(|| scope.map_or("worker", String::as_str))
                    .to_owned();
                let key = (scope.cloned(), worker);
                let previous = self
                    .events
                    .iter()
                    .find(|(_, existing)| {
                        worker_key(existing).is_some_and(|candidate| candidate == key)
                    })
                    .map(|(_, existing)| existing.clone());
                self.events.retain(|_, existing| {
                    worker_key(existing).is_none_or(|candidate| candidate != key)
                });
                let event = previous.map_or_else(
                    || event.clone(),
                    |previous| merge_subagent_event(&previous, event.clone()),
                );
                self.events.insert(event.seq, event);
            }
            Some(
                kind @ ("available_commands_update"
                | "current_model_update"
                | "current_mode_update"
                | "config_option_update"
                | NEXT_TURN_UPDATE),
            ) => {
                let scope = scope.cloned();
                self.events.retain(|_, existing| {
                    control_key(existing).is_none_or(|candidate| candidate != (scope.clone(), kind))
                });
                self.events.insert(event.seq, event);
            }
            Some(RESEARCH_UPDATE) => {
                if let Some(key) = research_key(&event) {
                    self.events
                        .retain(|_, existing| research_key(existing) != Some(key));
                    self.events.insert(event.seq, event);
                }
            }
            _ => {}
        }
    }
}

fn event_turn_id(event: &SessionEvent) -> Option<Uuid> {
    match &event.event {
        Event::PromptQueued { turn_id, .. }
        | Event::PromptCancelRequested { turn_id }
        | Event::PromptCancelled { turn_id }
        | Event::QueuedPromptDiscarded { turn_id } => Some(*turn_id),
        Event::PromptSubmitted { turn_id, .. }
        | Event::PromptFinished { turn_id }
        | Event::PromptFailed { turn_id, .. } => *turn_id,
        _ => {
            let (turn_id, ..) = research_key(event)?;
            Uuid::parse_str(turn_id).ok()
        }
    }
}

fn research_key(event: &SessionEvent) -> Option<(&str, &str, &str)> {
    let Event::OrchestrationUpdate { update, .. } = &event.event else {
        return None;
    };
    let text = |field: &str| update.get(field).and_then(Value::as_str);
    if text("sessionUpdate") != Some(RESEARCH_UPDATE) {
        return None;
    }
    let part = text("part").filter(|part| RESEARCH_PARTS.contains(part))?;
    let passage = if part == "passage" { text("id")? } else { "" };
    Some((text("turn_id")?, part, passage))
}

fn terminal_subagent_event(event: &SessionEvent) -> bool {
    let (Event::AgentUpdate { update } | Event::OrchestrationUpdate { update, .. }) = &event.event
    else {
        return false;
    };
    if update.get("sessionUpdate").and_then(Value::as_str) != Some("subagent_update") {
        return false;
    }
    let state = update.get("state");
    state
        .and_then(|state| state.get("state"))
        .and_then(Value::as_str)
        == Some("idle")
        && state
            .and_then(|state| state.get("stopReason"))
            .and_then(Value::as_str)
            .is_some()
}

fn is_usage_or_control_of(event: &SessionEvent, worker: &str) -> bool {
    let scope = usage_scope(event).or_else(|| control_key(event).map(|(scope, _)| scope));
    scope.flatten().as_deref() == Some(worker)
}

fn usage_scope(event: &SessionEvent) -> Option<Option<String>> {
    match &event.event {
        Event::AgentUpdate { update } if is_usage(update) => Some(None),
        Event::OrchestrationUpdate { session_id, update } if is_usage(update) => {
            Some(Some(session_id.clone()))
        }
        _ => None,
    }
}

fn worker_key(event: &SessionEvent) -> Option<(Option<String>, String)> {
    let (scope, update) = match &event.event {
        Event::AgentUpdate { update } => (None, update),
        Event::OrchestrationUpdate { session_id, update } => (Some(session_id.clone()), update),
        _ => return None,
    };
    if update.get("sessionUpdate").and_then(Value::as_str) != Some("subagent_update") {
        return None;
    }
    let worker = update
        .get("sessionId")
        .or_else(|| update.get("subagentId"))
        .and_then(Value::as_str)
        .unwrap_or_else(|| scope.as_deref().unwrap_or("worker"))
        .to_owned();
    Some((scope, worker))
}

fn control_key(event: &SessionEvent) -> Option<(Option<String>, &'static str)> {
    let (scope, update) = match &event.event {
        Event::AgentUpdate { update } => (None, update),
        Event::OrchestrationUpdate { session_id, update } => (Some(session_id.clone()), update),
        _ => return None,
    };
    match update.get("sessionUpdate").and_then(Value::as_str) {
        Some("available_commands_update") => Some((scope, "available_commands_update")),
        Some("current_model_update") => Some((scope, "current_model_update")),
        Some("current_mode_update") => Some((scope, "current_mode_update")),
        Some("config_option_update") => Some((scope, "config_option_update")),
        Some(NEXT_TURN_UPDATE) => Some((scope, NEXT_TURN_UPDATE)),
        _ => None,
    }
}

fn is_usage(update: &Value) -> bool {
    update.get("sessionUpdate").and_then(Value::as_str) == Some("usage_update")
}
