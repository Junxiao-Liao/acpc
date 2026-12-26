use acpc_protocol::events::Event;

use super::{LocalEventStore, OrchestrationUpdate, UsageRollup};

pub(super) async fn follow_lead_updates(
    updates: Vec<OrchestrationUpdate>,
    root_scope: &str,
    follow: &mut impl AsyncFnMut(serde_json::Value) -> Vec<serde_json::Value>,
) -> Vec<Event> {
    let mut followed = Vec::with_capacity(updates.len());
    for OrchestrationUpdate { session_id, update } in updates {
        let updates = if session_id == root_scope {
            follow(update).await
        } else {
            vec![update]
        };
        followed.extend(
            updates
                .into_iter()
                .map(|update| Event::OrchestrationUpdate {
                    session_id: session_id.clone(),
                    update,
                }),
        );
    }
    followed
}

pub(super) async fn write_orchestration_events(
    store: &LocalEventStore,
    logical_session_id: uuid::Uuid,
    events: Vec<Event>,
) -> anyhow::Result<()> {
    for event in events {
        store.enqueue_update(logical_session_id, event).await?;
    }
    Ok(())
}

pub(super) fn usage_for<'a>(
    usage: &'a mut Option<UsageRollup>,
    root_id: &str,
) -> &'a mut UsageRollup {
    if usage
        .as_ref()
        .is_none_or(|rollup| !rollup.has_root(root_id))
    {
        return usage.insert(UsageRollup::new(root_id.to_owned()));
    }
    usage.get_or_insert_with(|| UsageRollup::new(root_id.to_owned()))
}

pub(super) async fn output_updates(
    updates: Vec<OrchestrationUpdate>,
    output: &mut impl AsyncFnMut(OrchestrationUpdate) -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    for update in updates {
        output(update).await?;
    }
    Ok(())
}
