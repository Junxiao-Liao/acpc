use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

#[cfg(target_os = "linux")]
use acpc_core::LiveSession;
#[cfg(target_os = "linux")]
use acpc_core::approvals::BrokerCard;
use acpc_protocol::events::Event;
use uuid::Uuid;

use super::store::{BridgedState, RemoteWorks, WorkBackend};

enum Source {
    Bridged(Arc<BridgedState>),
    #[cfg(target_os = "linux")]
    Hosted(LiveSession),
}

#[cfg(target_os = "linux")]
fn attention_source_of(entry: &super::store::WorkEntry) -> Source {
    match &entry.backend {
        WorkBackend::Bridged(state) => Source::Bridged(std::sync::Arc::clone(state)),
        WorkBackend::Hosted { session, .. } => Source::Hosted(session.clone()),
    }
}

#[cfg(not(target_os = "linux"))]
fn attention_source_of(entry: &super::store::WorkEntry) -> Source {
    let WorkBackend::Bridged(state) = &entry.backend;
    Source::Bridged(state.clone())
}

#[cfg(target_os = "linux")]
async fn source_attention(source: &Source) -> Vec<serde_json::Value> {
    match source {
        Source::Bridged(state) => bridged_attention(state).await,
        Source::Hosted(session) => hosted_attention(session).await,
    }
}

#[cfg(not(target_os = "linux"))]
async fn source_attention(source: &Source) -> Vec<serde_json::Value> {
    let Source::Bridged(state) = source;
    bridged_attention(state).await
}

impl RemoteWorks {
    pub(crate) async fn attention(&self, owner: &str) -> Vec<serde_json::Value> {
        let entries = {
            let works = self.inner.works.lock().await;
            works
                .values()
                .filter(|entry| entry.owner == owner)
                .map(|entry| (entry.summary.id, attention_source_of(entry)))
                .collect::<Vec<_>>()
        };
        let mut output = Vec::new();
        for (id, source) in entries {
            let attention = source_attention(&source).await;
            output.extend(attention.into_iter().map(|mut item| {
                if let Some(map) = item.as_object_mut() {
                    map.insert("kind".to_owned(), serde_json::json!("work"));
                    map.insert("id".to_owned(), serde_json::json!(id));
                }
                item
            }));
        }
        output
    }
}

#[cfg(target_os = "linux")]
async fn hosted_attention(session: &LiveSession) -> Vec<serde_json::Value> {
    session
        .broker()
        .cards()
        .await
        .into_iter()
        .map(|card| match card {
            BrokerCard::Permission(card) => serde_json::json!({
                "decision_id": card.decision_id,
                "type": "permission",
                "origin": card.origin,
            }),
            BrokerCard::Form(view) => serde_json::json!({
                "decision_id": view.card.decision_id,
                "type": "form",
            }),
        })
        .collect()
}

async fn bridged_attention(state: &Arc<BridgedState>) -> Vec<serde_json::Value> {
    let history = state.history.lock().await;
    let snapshot = history.snapshot(Uuid::nil());
    let mut requested = BTreeMap::new();
    let mut resolved = BTreeSet::new();
    for event in snapshot.state.iter().chain(snapshot.events.iter()) {
        match &event.event {
            Event::PermissionRequested { card } => {
                requested.insert(
                    card.decision_id,
                    serde_json::json!({
                        "decision_id": card.decision_id,
                        "type": "permission",
                        "origin": card.origin,
                    }),
                );
            }
            Event::ElicitationRequested { card } => {
                requested.insert(
                    card.decision_id,
                    serde_json::json!({
                        "decision_id": card.decision_id,
                        "type": "form",
                    }),
                );
            }
            Event::PermissionResolved { decision_id, .. }
            | Event::PermissionWithdrawn { decision_id }
            | Event::ElicitationResolved { decision_id, .. } => {
                resolved.insert(*decision_id);
            }
            _ => {}
        }
    }
    requested
        .into_values()
        .filter(|item| {
            item.get("decision_id")
                .and_then(|value| value.as_str())
                .and_then(|value| Uuid::parse_str(value).ok())
                .is_some_and(|id| !resolved.contains(&id))
        })
        .collect()
}
