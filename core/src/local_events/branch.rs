use std::collections::HashMap;
use std::collections::HashSet;
use std::collections::hash_map::Entry;
use std::sync::Arc;

use acpc_protocol::events::{Event, NextTurnSettings, SessionEvent};
use acpc_protocol::history::HistoryPage;
use anyhow::ensure;
use serde_json::Value;
use uuid::Uuid;

use super::LocalEventStore;
use super::database::{
    EncodedEvent, immediate_transaction, insert_events, now_ms, numbered_events,
};
use super::history::page::HISTORY_PAGE_VERSION;
use super::orm;
use super::reconcile::events_closing_a_branch;

const FIELDS_NAMING_A_SESSION: [&str; 3] =
    ["parent_session_id", "senderSessionId", "recipientSessionId"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BranchPoint {
    pub session: Uuid,
    pub up_to_seq: i64,
}

impl BranchPoint {
    pub fn end_of(session: Uuid) -> Self {
        Self {
            session,
            up_to_seq: i64::MAX,
        }
    }
}

pub struct NewBranch<'a> {
    pub id: Uuid,
    pub point: BranchPoint,
    pub cwd: &'a str,
}

pub async fn branch_page(
    store: &LocalEventStore,
    point: BranchPoint,
    branch: Uuid,
) -> anyhow::Result<HistoryPage> {
    let events = numbered_events(
        branch,
        1,
        encoded(branch_events(store, point, branch).await?)?,
    );
    Ok(HistoryPage {
        version: HISTORY_PAGE_VERSION,
        logical_session_id: branch,
        head: events.last().map_or(0, |event| event.seq),
        floor: 1,
        before: None,
        state: Vec::new(),
        events: events.to_vec(),
        joined: false,
    })
}

impl LocalEventStore {
    pub async fn create_branch(
        &self,
        branch: NewBranch<'_>,
        added: Vec<Event>,
    ) -> anyhow::Result<Arc<[SessionEvent]>> {
        let NewBranch { id, point, cwd } = branch;
        let cwd = cwd.to_owned();
        let copied = branch_events(self, point, id).await?;
        let events = encoded(copied.into_iter().chain(added))?;
        self.write_exclusively(async move |mut db| {
            let mut transaction = immediate_transaction(&mut db).await?;
            let key = id.to_string();
            let now = now_ms()?;
            orm::SessionRow::create()
                .logical_session_id(key.clone())
                .cwd(cwd)
                .created_at_ms(now)
                .last_activity_ms(now)
                .parent_session_id(Some(point.session.to_string()))
                .fork_seq(Some(point.up_to_seq))
                .title(None::<String>)
                .exec(&mut transaction)
                .await?;
            insert_events(&mut transaction, &key, 1, &events).await?;
            transaction.commit().await?;
            Ok(numbered_events(id, 1, events))
        })
        .await
    }
}

fn encoded(events: impl IntoIterator<Item = Event>) -> anyhow::Result<Vec<EncodedEvent>> {
    events.into_iter().map(EncodedEvent::new).collect()
}

async fn branch_events(
    store: &LocalEventStore,
    point: BranchPoint,
    branch: Uuid,
) -> anyhow::Result<Vec<Event>> {
    ensure!(
        store.exists(point.session).await?,
        "unknown logical session"
    );
    let stored = store.lead_events(point.session, point.up_to_seq).await?;
    Ok(events_of_branch(stored, point.session, branch))
}

fn events_of_branch(stored: Vec<Event>, source: Uuid, branch: Uuid) -> Vec<Event> {
    let started: HashSet<Uuid> = stored
        .iter()
        .filter_map(|event| match event {
            Event::PromptSubmitted { turn_id, .. } => *turn_id,
            _ => None,
        })
        .collect();
    let kept = stored
        .into_iter()
        .filter(|event| belongs_to_a_branch(event, &started));
    let (source, branch) = (source.to_string(), branch.to_string());
    let mut events = vec![Event::SessionCreated];
    events.extend(final_state_of_workers(kept).map(|event| renamed(event, &source, &branch)));
    let closing = events_closing_a_branch(&events);
    events.extend(closing);
    events
}

fn belongs_to_a_branch(event: &Event, started: &HashSet<Uuid>) -> bool {
    match event {
        Event::SessionCreated | Event::HarnessBound { .. } | Event::HandoffCompiled { .. } => false,
        Event::PromptQueued { turn_id, .. } => started.contains(turn_id),
        Event::AgentUpdate { update } => NextTurnSettings::from_update(update).is_none(),
        _ => true,
    }
}

fn final_state_of_workers(events: impl Iterator<Item = Event>) -> impl Iterator<Item = Event> {
    let mut kept: Vec<Event> = Vec::new();
    let mut first_seen: HashMap<WorkerRun, usize> = HashMap::new();
    for event in events {
        let Some(run) = worker_run(&event) else {
            kept.push(event);
            continue;
        };
        match first_seen.entry(run) {
            Entry::Vacant(entry) => {
                entry.insert(kept.len());
                kept.push(event);
            }
            Entry::Occupied(entry) => {
                if let Some(earlier) = kept.get_mut(*entry.get()) {
                    add_later_state(earlier, event);
                }
            }
        }
    }
    kept.into_iter()
}

type WorkerRun = (String, String, Option<i64>);

fn worker_run(event: &Event) -> Option<WorkerRun> {
    let Event::OrchestrationUpdate { session_id, update } = event else {
        return None;
    };
    let text_of = |field: &str| update.get(field).and_then(Value::as_str);
    (text_of("sessionUpdate") == Some("subagent_update")).then(|| {
        let worker = text_of("sessionId")
            .or_else(|| text_of("subagentId"))
            .unwrap_or(session_id);
        let run = update.get("spawn_seq").and_then(Value::as_i64);
        (session_id.clone(), worker.to_owned(), run)
    })
}

fn add_later_state(earlier: &mut Event, later: Event) {
    if let (
        Event::OrchestrationUpdate { update, .. },
        Event::OrchestrationUpdate { update: later, .. },
    ) = (earlier, later)
        && let (Value::Object(fields), Value::Object(later)) = (update, later)
    {
        fields.extend(later);
    }
}

fn renamed(event: Event, source: &str, branch: &str) -> Event {
    let Event::OrchestrationUpdate {
        mut session_id,
        mut update,
    } = event
    else {
        return event;
    };
    if session_id == source {
        branch.clone_into(&mut session_id);
    }
    for field in FIELDS_NAMING_A_SESSION {
        if let Some(value) = update.get_mut(field)
            && value.as_str() == Some(source)
        {
            *value = Value::from(branch);
        }
    }
    Event::OrchestrationUpdate { session_id, update }
}
