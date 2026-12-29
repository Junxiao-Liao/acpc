use super::{
    ActiveContext, Arc, AssignmentLifecycle, CancelSubagentOutput, ControlShared,
    SubagentAssignmentRecord, output,
};
use crate::local_events::subagent_assignments::{
    STATUS_CANCELLED, STATUS_COMPLETED, STATUS_FAILED, STATUS_ORPHANED,
};
use crate::turn_queue::CancellationOrigin;

pub(crate) async fn cancel_subagent(
    shared: Arc<ControlShared>,
    active: ActiveContext,
    handle: String,
) -> Result<String, String> {
    if !cancel_live(&shared, &active, &handle).await {
        let state = ended_state(&shared, &active, &handle)
            .await
            .ok_or_else(|| format!("unknown child handle '{handle}'"))?;
        return output(CancelSubagentOutput { handle, state });
    }
    shared.notify_changed();
    loop {
        let notified = shared.state_changed.notified();
        tokio::pin!(notified);
        notified.as_mut().enable();
        if let Some(state) = ended_state(&shared, &active, &handle).await {
            return output(CancelSubagentOutput { handle, state });
        }
        tokio::select! {
            _ = active.sender.cancellation.cancelled() => {
                return Err("orchestration turn cancelled".to_owned());
            }
            _ = notified.as_mut() => {}
        }
    }
}

async fn cancel_live(shared: &ControlShared, active: &ActiveContext, handle: &str) -> bool {
    let state = shared.state.lock().await;
    let live = state.assignments.get(handle).filter(|entry| {
        entry.parent_scope == active.scope && entry.generation == active.generation && entry.live()
    });
    if let Some(entry) = live {
        entry
            .cancellation
            .cancel(CancellationOrigin::ExplicitSubagentCancel);
    }
    live.is_some()
}

async fn ended_state(
    shared: &ControlShared,
    active: &ActiveContext,
    handle: &str,
) -> Option<AssignmentLifecycle> {
    let remembered = {
        let state = shared.state.lock().await;
        state
            .assignments
            .get(handle)
            .filter(|entry| entry.parent_scope == active.scope)
            .map(|entry| (entry.live(), entry.state))
    };
    match remembered {
        Some((true, _)) => None,
        Some((false, state)) => Some(state),
        None => active
            .config
            .store
            .load_subagent_assignment(&active.config.logical_session_id, handle)
            .await
            .ok()
            .flatten()
            .filter(|record| record.parent_scope == active.scope)
            .and_then(|record| state_in_the_ledger(&record)),
    }
}

fn state_in_the_ledger(record: &SubagentAssignmentRecord) -> Option<AssignmentLifecycle> {
    match record.status.as_str() {
        STATUS_COMPLETED => Some(AssignmentLifecycle::Done),
        STATUS_FAILED | STATUS_ORPHANED => Some(AssignmentLifecycle::Failed),
        STATUS_CANCELLED => Some(AssignmentLifecycle::Cancelled),
        _ => None,
    }
}
