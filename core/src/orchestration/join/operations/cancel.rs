use super::{
    ActiveContext, Arc, CancelSubagentOutput, CancelSubagentStatus, ControlShared, output,
};
use crate::turn_queue::CancellationOrigin;

pub(crate) async fn cancel_subagent(
    shared: Arc<ControlShared>,
    active: ActiveContext,
    handle: String,
) -> Result<String, String> {
    let (label, already_finished, terminal_state) = {
        let mut state = shared.state.lock().await;
        let Some(entry) = state.assignments.get_mut(&handle).filter(|entry| {
            entry.parent_scope == active.scope && entry.generation == active.generation
        }) else {
            return Err(format!("unknown child handle '{handle}'"));
        };
        let label = entry.worker.clone();
        if entry.live() {
            entry
                .cancellation
                .cancel(CancellationOrigin::ExplicitSubagentCancel);
            (label, false, None)
        } else {
            (label, true, Some(entry.state))
        }
    };
    shared.notify_changed();
    if already_finished {
        return output(CancelSubagentOutput {
            handle,
            label,
            status: CancelSubagentStatus::AlreadyFinished,
            already_finished: true,
            terminal_state,
        });
    }
    loop {
        let notified = shared.state_changed.notified();
        tokio::pin!(notified);
        notified.as_mut().enable();
        let done = {
            let state = shared.state.lock().await;
            state
                .assignments
                .get(&handle)
                .is_none_or(|entry| !entry.live())
        };
        if done {
            return output(CancelSubagentOutput {
                handle,
                label,
                status: CancelSubagentStatus::Cancelled,
                already_finished: false,
                terminal_state: None,
            });
        }
        tokio::select! {
            _ = active.sender.cancellation.cancelled() => {
                return Err("orchestration turn cancelled".to_owned());
            }
            _ = notified.as_mut() => {}
        }
    }
}
