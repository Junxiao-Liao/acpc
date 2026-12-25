use acpc_protocol::events::Event;

use super::delivery::ProjectionBudget;
use super::{
    LocalEventStore, OrchestrationUpdate, PROJECTION_BOUND_NOTICE, ProjectionMessage, UsageRollup,
    expand_message, t,
};

pub(super) fn essential_update(update: &serde_json::Value) -> bool {
    matches!(
        update
            .get("sessionUpdate")
            .and_then(serde_json::Value::as_str),
        Some(
            "session_message"
                | "subagent_update"
                | "available_commands_update"
                | "current_model_update"
                | "current_mode_update"
                | "config_option_update"
                | acpc_protocol::orchestration::RESEARCH_UPDATE,
        )
    )
}

pub(super) fn capped_updates(
    event: ProjectionMessage,
    usage: &mut UsageRollup,
    budget: &mut ProjectionBudget,
) -> Vec<OrchestrationUpdate> {
    let expanded = expand_message(event, usage);
    let mut admitted = Vec::with_capacity(expanded.len());
    let mut dropped = false;
    for update in expanded {
        if budget.admit(&update) {
            admitted.push(update);
        } else {
            dropped = true;
        }
    }
    if dropped && !budget.truncation_notice_sent {
        budget.truncation_notice_sent = true;
        if let Some(first) = admitted.first() {
            admitted.push(OrchestrationUpdate {
                session_id: first.session_id.clone(),
                update: serde_json::json!({
                    "sessionUpdate":"session_notice",
                    "message": t!(PROJECTION_BOUND_NOTICE).to_string()
                }),
            });
        }
    }
    admitted
}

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
