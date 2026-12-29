use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use acpc_protocol::elicitation::FormOutcome;
use acpc_protocol::events::{Event, NextTurnSettings, SessionEvent};
use anyhow::{anyhow, ensure};
use rust_i18n::t;
use serde_json::{Value, json};
use uuid::Uuid;

use super::database::{EncodedEvent, append_events, ends_a_turn, numbered_events, session_exists};
use crate::local_events::LocalEventStore;
use crate::local_events::subagent_assignments::{
    STATUS_CANCELLED, STATUS_ORPHANED, SubagentAssignmentRecord, orphan_running_assignments_tx,
    settle_research_assignments_tx,
};
use crate::orchestration::strings::ORPHANED_SUBAGENT_NOTICE;

const RECONCILIATION_SQL: &str = "SELECT seq, kind, payload FROM session_events WHERE logical_session_id = ?1 AND (kind IN ('prompt_submitted','prompt_cancelled','prompt_finished','prompt_failed','permission_requested','permission_resolved','permission_withdrawn','elicitation_requested','elicitation_resolved') OR (kind = 'orchestration_update' AND payload LIKE '%\"sessionUpdate\":\"subagent_update\"%')) ORDER BY seq ASC";

const WAITING_CHANGES_SQL: &str = "SELECT payload FROM session_events WHERE logical_session_id = ?1 AND kind = 'agent_update' AND payload LIKE '%\"sessionUpdate\":\"next_turn_update\"%' ORDER BY seq DESC LIMIT 1";

#[derive(Default)]
struct OrderedIds {
    ids: Vec<Uuid>,
    present: HashSet<Uuid>,
}

impl OrderedIds {
    fn insert(&mut self, id: Uuid) {
        if self.present.insert(id) {
            self.ids.push(id);
        }
    }

    fn remove(&mut self, id: Uuid) {
        if self.present.remove(&id) {
            self.ids.retain(|candidate| *candidate != id);
        }
    }

    fn clear(&mut self) {
        self.ids.clear();
        self.present.clear();
    }
}

#[derive(Default)]
struct PendingReconciliation {
    submitted_prompts: OrderedIds,
    anonymous_submitted: bool,
    permissions: OrderedIds,
    elicitations: OrderedIds,
    subagents: BTreeMap<(String, String), (String, Value)>,
}

impl PendingReconciliation {
    fn apply(&mut self, event: &Event) {
        match event {
            Event::PromptSubmitted { turn_id, .. } => match turn_id {
                Some(turn_id) => self.submitted_prompts.insert(*turn_id),
                None => self.anonymous_submitted = true,
            },
            Event::PromptCancelled { turn_id } => self.submitted_prompts.remove(*turn_id),
            Event::PromptFinished { turn_id } | Event::PromptFailed { turn_id, .. } => {
                if let Some(turn_id) = turn_id {
                    self.submitted_prompts.remove(*turn_id);
                } else {
                    self.submitted_prompts.clear();
                    self.anonymous_submitted = false;
                }
            }
            Event::PermissionRequested { card } => self.permissions.insert(card.decision_id),
            Event::PermissionResolved { decision_id, .. }
            | Event::PermissionWithdrawn { decision_id } => self.permissions.remove(*decision_id),
            Event::ElicitationRequested { card } => self.elicitations.insert(card.decision_id),
            Event::ElicitationResolved { decision_id, .. } => {
                self.elicitations.remove(*decision_id);
            }
            Event::OrchestrationUpdate { session_id, update } => {
                if let Some((key, terminal)) = subagent_key(session_id, update) {
                    if terminal {
                        self.subagents.remove(&key);
                    } else {
                        self.subagents
                            .insert(key, (session_id.clone(), update.clone()));
                    }
                }
            }
            _ => {}
        }
    }

    fn events(
        self,
        orphaned: &[SubagentAssignmentRecord],
        research: &[String],
        end_of_workers: &str,
    ) -> Vec<Event> {
        let mut events = Vec::new();
        for turn_id in self.submitted_prompts.ids {
            events.push(Event::PromptFailed {
                turn_id: Some(turn_id),
                reason: Some("interrupted_by_crash".to_owned()),
            });
        }
        if self.anonymous_submitted {
            events.push(Event::PromptFailed {
                turn_id: None,
                reason: Some("interrupted_by_crash".to_owned()),
            });
        }
        for decision_id in self.permissions.ids {
            events.push(Event::PermissionWithdrawn { decision_id });
        }
        for decision_id in self.elicitations.ids {
            events.push(Event::ElicitationResolved {
                decision_id,
                outcome: FormOutcome::Cancelled,
                answers: None,
            });
        }
        let ledger_keys = orphaned
            .iter()
            .map(|record| (record.parent_scope.clone(), record.handle.clone()))
            .collect::<HashSet<_>>();
        for (key, (session_id, update)) in self.subagents {
            if ledger_keys.contains(&key) {
                continue;
            }
            let mut update = update;
            if let Some(object) = update.as_object_mut() {
                object.insert(
                    "state".to_owned(),
                    json!({"state":"idle","stopReason":end_of_workers}),
                );
                object.remove("elapsed_ms");
            }
            events.push(Event::OrchestrationUpdate { session_id, update });
        }
        for record in orphaned {
            events.push(orphaned_assignment_event(record));
            if !research.contains(&record.handle) {
                events.push(orphaned_assignment_notice_event(record));
            }
        }
        events
    }
}

pub(super) fn events_closing_a_branch(events: &[Event]) -> Vec<Event> {
    let mut pending = PendingReconciliation::default();
    events.iter().for_each(|event| pending.apply(event));
    let unfinished = std::mem::take(&mut pending.submitted_prompts).ids;
    unfinished
        .into_iter()
        .map(|turn_id| Event::PromptCancelled { turn_id })
        .chain(pending.events(&[], &[], STATUS_CANCELLED))
        .collect()
}

fn orphaned_assignment_event(record: &SubagentAssignmentRecord) -> Event {
    let mut update = json!({
        "sessionUpdate":"subagent_update",
        "sessionId":record.handle,
        "title":record.worker_name,
        "description":"ACP delegated worker",
        "state":{"state":"idle","stopReason":"orphaned"},
        "parent_session_id":record.parent_scope,
        "tier":record.tier,
        "worker_name":record.worker_name,
        "spawn_seq":record.spawn_seq,
        "harness_id":record.harness_id,
    });
    if let Some(native_session_id) = record.native_session_id.as_deref()
        && let Some(map) = update.as_object_mut()
    {
        map.insert("native_session_id".to_owned(), json!(native_session_id));
    }
    Event::OrchestrationUpdate {
        session_id: record.parent_scope.clone(),
        update,
    }
}

fn orphaned_assignment_notice_event(record: &SubagentAssignmentRecord) -> Event {
    Event::OrchestrationUpdate {
        session_id: record.parent_scope.clone(),
        update: json!({
            "sessionUpdate":"session_notice",
            "message": t!(ORPHANED_SUBAGENT_NOTICE, worker = record.worker_name.as_str(), handle = record.handle.as_str()).to_string(),
            "parent_session_id": record.parent_scope,
            "tier": record.tier,
            "worker_name": record.worker_name,
            "spawn_seq": record.spawn_seq,
        }),
    }
}

fn subagent_key(scope: &str, update: &Value) -> Option<((String, String), bool)> {
    if update.get("sessionUpdate").and_then(Value::as_str) != Some("subagent_update") {
        return None;
    }
    let worker = update
        .get("sessionId")
        .or_else(|| update.get("subagentId"))
        .and_then(Value::as_str)
        .unwrap_or(scope)
        .to_owned();
    let state = update.get("state");
    let terminal = state
        .and_then(|state| state.get("state"))
        .and_then(Value::as_str)
        == Some("idle")
        && state
            .and_then(|state| state.get("stopReason"))
            .and_then(Value::as_str)
            .is_some();
    Some(((scope.to_owned(), worker), terminal))
}

impl LocalEventStore {
    pub(super) async fn reconcile_claimed(&self, logical_session_id: Uuid) -> anyhow::Result<()> {
        self.write_status.forget_failure(logical_session_id);
        let key = logical_session_id.to_string();
        let running = self.running_subagent_assignments(&key).await?;
        let mut progress_snapshots = HashMap::new();
        for record in running {
            if let Some(snapshot) = crate::orchestration::recovery::compile_progress_snapshot(
                self,
                &key,
                &record.handle,
            )
            .await
            {
                progress_snapshots.insert(record.handle.clone(), snapshot);
            }
        }
        let committed = self
            .write_exclusively(move |db| {
                reconcile_session(db, logical_session_id, progress_snapshots)
            })
            .await?;
        self.announce(logical_session_id, &committed);
        if committed.iter().any(ends_a_turn) {
            self.schedule_checkpoint(logical_session_id);
        }
        Ok(())
    }

    pub(super) fn announce(&self, logical_session_id: Uuid, committed: &Arc<[SessionEvent]>) {
        if !committed.is_empty() {
            let _ = self
                .write_status
                .broadcast_sender(logical_session_id)
                .send(Arc::clone(committed));
        }
    }
}

async fn changes_were_waiting(
    transaction: &mut toasty::Transaction<'_>,
    key: &str,
) -> anyhow::Result<bool> {
    let rows = toasty::sql::query(WAITING_CHANGES_SQL)
        .bind(key)
        .exec(transaction)
        .await?;
    let latest = rows
        .first()
        .and_then(|row| row.as_record())
        .and_then(|row| row.fields.first())
        .and_then(crate::db::value_as_string)
        .and_then(|payload| serde_json::from_str::<Event>(&payload).ok());
    Ok(match latest {
        Some(Event::AgentUpdate { update }) => NextTurnSettings::from_update(&update)
            .is_some_and(|settings| settings != NextTurnSettings::default()),
        _ => false,
    })
}

async fn reconcile_session(
    mut db: toasty::Db,
    logical_session_id: Uuid,
    progress_snapshots: HashMap<String, String>,
) -> anyhow::Result<Arc<[SessionEvent]>> {
    let key = logical_session_id.to_string();
    let mut transaction = super::database::immediate_transaction(&mut db).await?;
    if !session_exists(&mut transaction, &key).await? {
        return Ok(Arc::default());
    }
    let rows = toasty::sql::query(RECONCILIATION_SQL)
        .bind(key.as_str())
        .exec(&mut transaction)
        .await?;
    let mut pending = PendingReconciliation::default();
    for row in &rows {
        let fields = row
            .as_record()
            .ok_or_else(|| anyhow!("reconciliation row is not a record"))?;
        let payload = fields
            .fields
            .get(2)
            .and_then(crate::db::value_as_string)
            .ok_or_else(|| anyhow!("reconciliation event payload is not text"))?;
        let event = serde_json::from_str::<Event>(&payload)
            .map_err(|_| anyhow!("stored session event is invalid"))?;
        pending.apply(&event);
    }
    let orphaned = orphan_running_assignments_tx(&mut transaction, &key, |record| {
        crate::orchestration::policy::orphaned_summary(
            record.worker_name.as_str(),
            progress_snapshots
                .get(&record.handle)
                .map(std::string::String::as_str),
        )
        .unwrap_or_default()
    })
    .await?;
    let research = settle_research_assignments_tx(&mut transaction, &key).await?;
    let turn_was_running = !pending.submitted_prompts.ids.is_empty();
    let mut events = pending.events(&orphaned, &research, STATUS_ORPHANED);
    if turn_was_running && changes_were_waiting(&mut transaction, &key).await? {
        let update = NextTurnSettings::default().to_update();
        events.push(Event::AgentUpdate { update });
    }
    if events.is_empty() {
        transaction.commit().await?;
        return Ok(Arc::default());
    }
    ensure!(
        events
            .iter()
            .all(|event| !matches!(event, Event::SessionCreated)),
        "SessionCreated is only written by create"
    );
    let events = events
        .into_iter()
        .map(EncodedEvent::new)
        .collect::<anyhow::Result<Vec<_>>>()?;
    let first_seq = append_events(&mut transaction, &key, &events).await?;
    transaction.commit().await?;
    Ok(numbered_events(logical_session_id, first_seq, events))
}
