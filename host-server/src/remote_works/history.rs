use std::collections::{BTreeMap, VecDeque};

use acpc_protocol::events::{Event, SessionEvent, merge_subagent_event};
use serde_json::Value;
use uuid::Uuid;

const MAX_SPARSE_STATE: usize = 256;

#[derive(Default)]
pub(super) struct BridgeHistory {
    events: VecDeque<SessionEvent>,
    prefix: BTreeMap<i64, SessionEvent>,
    head: i64,
}

#[derive(serde::Serialize)]
pub(super) struct BridgeSnapshot {
    pub version: u8,
    pub logical_session_id: Uuid,
    pub head: i64,
    pub floor: i64,
    pub state: Vec<SessionEvent>,
    pub events: Vec<SessionEvent>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum BridgeEventRejection {
    WrongSession,
    Duplicate,
    Gap,
    Replaced,
    ExcessState,
}

impl BridgeHistory {
    pub(super) fn push(
        &mut self,
        event: SessionEvent,
        logical_session_id: Uuid,
        retention: usize,
    ) -> Result<(), BridgeEventRejection> {
        if event.logical_session_id != logical_session_id {
            return Err(BridgeEventRejection::WrongSession);
        }
        if event.seq <= self.head {
            return Err(BridgeEventRejection::Duplicate);
        }
        if event.seq != self.head + 1 {
            return Err(BridgeEventRejection::Gap);
        }
        let seq = event.seq;
        self.events.push_back(event);
        while self.events.len() > retention {
            if let Some(evicted) = self.events.pop_front() {
                self.fold(evicted)?;
            }
        }
        self.head = seq;
        Ok(())
    }

    pub(super) fn tail_after(&self, after_seq: i64, limit: usize) -> Vec<SessionEvent> {
        self.events
            .iter()
            .filter(|event| event.seq > after_seq)
            .take(limit)
            .cloned()
            .collect()
    }

    pub(super) fn snapshot(&self, logical_session_id: Uuid) -> BridgeSnapshot {
        BridgeSnapshot {
            version: 1,
            logical_session_id,
            head: self.head(),
            floor: self.floor(),
            state: self.prefix.values().cloned().collect(),
            events: self.events.iter().cloned().collect(),
        }
    }

    pub(super) fn head(&self) -> i64 {
        self.head
    }

    fn floor(&self) -> i64 {
        self.events.front().map_or(1, |event| event.seq)
    }

    fn fold(&mut self, evicted: SessionEvent) -> Result<(), BridgeEventRejection> {
        match &evicted.event {
            Event::HarnessBound { .. } => {
                self.prefix
                    .retain(|_, event| !matches!(event.event, Event::HarnessBound { .. }));
                self.prefix.insert(evicted.seq, evicted);
            }
            Event::PermissionRequested { .. } | Event::ElicitationRequested { .. } => {
                self.prefix.insert(evicted.seq, evicted);
            }
            Event::PermissionResolved { decision_id, .. }
            | Event::PermissionWithdrawn { decision_id } => {
                let decision_id = *decision_id;
                self.prefix.retain(|_, event| match &event.event {
                    Event::PermissionRequested { card } => card.decision_id != decision_id,
                    _ => true,
                });
            }
            Event::ElicitationResolved { decision_id, .. } => {
                let decision_id = *decision_id;
                self.prefix.retain(|_, event| match &event.event {
                    Event::ElicitationRequested { card } => card.decision_id != decision_id,
                    _ => true,
                });
            }
            Event::PromptQueued { .. } | Event::PromptCancelRequested { .. } => {
                self.prefix.insert(evicted.seq, evicted);
            }
            Event::PromptSubmitted {
                turn_id,
                source_turn_id,
                ..
            } => {
                let queued_turn_id = source_turn_id.or(*turn_id);
                self.prefix.retain(|_, event| match &event.event {
                    Event::PromptQueued {
                        turn_id: queued, ..
                    } => Some(*queued) != queued_turn_id,
                    _ => true,
                });
                self.prefix.insert(evicted.seq, evicted);
            }
            Event::QueuedPromptDiscarded { turn_id } => {
                let turn_id = *turn_id;
                self.prefix.retain(|_, event| match &event.event {
                    Event::PromptQueued {
                        turn_id: queued, ..
                    } => *queued != turn_id,
                    _ => true,
                });
            }
            Event::PromptCancelled { turn_id } => {
                let turn_id = *turn_id;
                self.prefix
                    .retain(|_, event| event_turn_id(event) != Some(turn_id));
            }
            Event::PromptFinished { turn_id } | Event::PromptFailed { turn_id, .. } => {
                let resolved = *turn_id;
                self.prefix.retain(|_, event| match resolved {
                    Some(turn_id) => event_turn_id(event) != Some(turn_id),
                    None => !matches!(
                        event.event,
                        Event::PromptQueued { .. }
                            | Event::PromptSubmitted { .. }
                            | Event::PromptCancelRequested { .. }
                    ),
                });
            }
            Event::AgentUpdate { update } => {
                let update = update.clone();
                self.fold_update(evicted, &update, None)?;
            }
            Event::OrchestrationUpdate { session_id, update } => {
                let update = update.clone();
                let session_id = session_id.clone();
                self.fold_update(evicted, &update, Some(&session_id))?;
            }
            _ => {}
        }
        if self.prefix.len() > MAX_SPARSE_STATE {
            return Err(BridgeEventRejection::ExcessState);
        }
        Ok(())
    }

    fn fold_update(
        &mut self,
        evicted: SessionEvent,
        update: &Value,
        scope: Option<&String>,
    ) -> Result<(), BridgeEventRejection> {
        match update.get("sessionUpdate").and_then(Value::as_str) {
            Some("usage_update") => {
                let scope = scope.cloned();
                self.prefix.retain(|_, event| {
                    !usage_scope(event).is_some_and(|candidate| candidate == scope)
                });
                self.prefix.insert(evicted.seq, evicted);
            }
            Some("subagent_update") => {
                let worker = update
                    .get("sessionId")
                    .or_else(|| update.get("subagentId"))
                    .and_then(Value::as_str)
                    .unwrap_or(scope.map_or("worker", String::as_str))
                    .to_owned();
                let scope = scope.cloned();
                let key = (scope.clone(), worker.clone());
                let previous = self
                    .prefix
                    .iter()
                    .find(|(_, event)| worker_key(event).is_some_and(|candidate| candidate == key))
                    .map(|(_, event)| event.clone());
                self.prefix.retain(|_, event| {
                    !worker_key(event).is_some_and(|candidate| candidate == key)
                });
                let evicted = previous.map_or_else(
                    || evicted.clone(),
                    |previous| merge_subagent_event(&previous, evicted.clone()),
                );
                self.prefix.insert(evicted.seq, evicted);
            }
            Some(
                kind @ ("available_commands_update"
                | "current_model_update"
                | "current_mode_update"
                | "config_option_update"),
            ) => {
                let scope = scope.cloned();
                self.prefix.retain(|_, event| {
                    control_key(event).is_none_or(|candidate| candidate != (scope.clone(), kind))
                });
                self.prefix.insert(evicted.seq, evicted);
            }
            _ => {}
        }
        Ok(())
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
        _ => None,
    }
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
        .unwrap_or(scope.as_deref().unwrap_or("worker"))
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
        _ => None,
    }
}

fn is_usage(update: &Value) -> bool {
    update.get("sessionUpdate").and_then(Value::as_str) == Some("usage_update")
}
