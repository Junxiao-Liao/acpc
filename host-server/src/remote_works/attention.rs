#[cfg(target_os = "linux")]
use acpc_core::LiveSession;
#[cfg(target_os = "linux")]
use acpc_core::approvals::BrokerCard;
use serde_json::Value;

use super::history::OpenDecision;
use super::store::{RemoteWorks, WorkBackend};

enum Source {
    Bridged(Vec<OpenDecision>),
    #[cfg(target_os = "linux")]
    Hosted(LiveSession),
}

#[cfg(target_os = "linux")]
fn attention_source_of(entry: &super::store::WorkEntry) -> Source {
    match &entry.backend {
        WorkBackend::Bridged(bridged) => Source::Bridged(bridged.history.open_decisions().to_vec()),
        WorkBackend::Hosted { session, .. } => Source::Hosted(session.clone()),
    }
}

#[cfg(not(target_os = "linux"))]
fn attention_source_of(entry: &super::store::WorkEntry) -> Source {
    let WorkBackend::Bridged(bridged) = &entry.backend;
    Source::Bridged(bridged.history.open_decisions().to_vec())
}

#[cfg(target_os = "linux")]
async fn source_attention(source: &Source) -> Vec<Value> {
    match source {
        Source::Bridged(open) => open.iter().map(OpenDecision::attention).collect(),
        Source::Hosted(session) => hosted_attention(session).await,
    }
}

#[cfg(not(target_os = "linux"))]
async fn source_attention(source: &Source) -> Vec<Value> {
    let Source::Bridged(open) = source;
    open.iter().map(OpenDecision::attention).collect()
}

impl RemoteWorks {
    pub(crate) async fn attention(&self, owner: &str) -> Vec<Value> {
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
async fn hosted_attention(session: &LiveSession) -> Vec<Value> {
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
