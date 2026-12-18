use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

#[cfg(target_os = "linux")]
use acpc_core::LiveSession;
#[cfg(target_os = "linux")]
use acpc_core::approvals::BrokerCard;
use acpc_protocol::events::Event;
use uuid::Uuid;

use super::store::{BridgedState, RemoteWorks, WorkBackend};

impl RemoteWorks {
    pub(crate) async fn attention(&self, owner: &str) -> Vec<serde_json::Value> {
        enum Source {
            Bridged(Arc<BridgedState>),
            #[cfg(target_os = "linux")]
            Hosted(LiveSession),
        }
        let entries = {
            let works = self.inner.works.lock().await;
            works
                .values()
                .filter(|entry| entry.owner == owner)
                .map(|entry| {
                    let source = match &entry.backend {
                        WorkBackend::Bridged(state) => Source::Bridged(state.clone()),
                        #[cfg(target_os = "linux")]
                        WorkBackend::Hosted { session, .. } => Source::Hosted(session.clone()),
                    };
                    (entry.summary.id, source)
                })
                .collect::<Vec<_>>()
        };
        let mut output = Vec::new();
        for (id, source) in entries {
            let attention = match source {
                Source::Bridged(state) => bridged_attention(&state).await,
                #[cfg(target_os = "linux")]
                Source::Hosted(session) => hosted_attention(&session).await,
            };
            output.extend(attention.into_iter().map(|mut item| {
                item["kind"] = serde_json::json!("work");
                item["id"] = serde_json::json!(id);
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
