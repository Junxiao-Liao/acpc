use std::collections::HashSet;

use super::delegate::{prepare_assignment, start_assignments};
use super::{
    ActiveContext, Arc, ControlShared, DelegatedTask, MessageSubagentOutput, MessageSubagentStatus,
    output, sanitize_task,
};
use crate::orchestration::boards::{LiveInbox, board_of_handle};
use crate::orchestration::projection::{publish, scoped_with_meta, session_message};

pub(crate) async fn message_subagent(
    shared: Arc<ControlShared>,
    active: ActiveContext,
    handle: String,
    message: String,
) -> Result<String, String> {
    if active.sender.cancellation.is_cancelled() {
        return Err("orchestration turn cancelled".to_owned());
    }
    if let Some(board) = board_of_handle(&handle) {
        return shared.post_as_lead(&active, board, &message).await;
    }
    let message = sanitize_task(&shared, &message);
    if message.trim().is_empty() {
        return Err("message must be a non-empty string".to_owned());
    }
    if let Some(status) = try_deliver_live(&shared, &active, &handle, &message).await? {
        return output(MessageSubagentOutput { handle, status });
    }
    let task = DelegatedTask {
        label: None,
        task: Some(message),
        candidate: None,
        resume_handle: Some(handle.clone()),
        timeout_secs: None,
        allowed_tools: None,
        denied_tools: None,
        board: None,
    };
    let mut resume_handles = HashSet::new();
    let prepared = prepare_assignment(&shared, &active, task, &mut resume_handles).await?;
    Box::pin(start_assignments(&shared, &active, vec![prepared])).await?;
    shared.notify_changed();
    output(MessageSubagentOutput {
        handle,
        status: MessageSubagentStatus::Continued,
    })
}

async fn try_deliver_live(
    shared: &Arc<ControlShared>,
    active: &ActiveContext,
    handle: &str,
    message: &str,
) -> Result<Option<MessageSubagentStatus>, String> {
    let live = {
        let state = shared.state.lock().await;
        state
            .assignments
            .get(handle)
            .filter(|entry| {
                entry.parent_scope == active.scope && entry.generation == active.generation
            })
            .and_then(|entry| Some((LiveInbox::of(entry)?, entry.meta.clone())))
    };
    let Some((inbox, meta)) = live else {
        return Ok(None);
    };
    if let Some(status) = inbox.deliver(message) {
        let _ = publish(
            &active.sender,
            scoped_with_meta(
                handle,
                &meta,
                session_message(&active.scope, handle, message),
            ),
        )
        .await;
        return Ok(Some(status));
    }
    wait_until_terminal(shared, active, handle).await?;
    Ok(None)
}

async fn wait_until_terminal(
    shared: &Arc<ControlShared>,
    active: &ActiveContext,
    handle: &str,
) -> Result<(), String> {
    loop {
        let notified = shared.state_changed.notified();
        tokio::pin!(notified);
        notified.as_mut().enable();
        let still_live = {
            let state = shared.state.lock().await;
            state.assignments.get(handle).is_some_and(|entry| {
                entry.parent_scope == active.scope
                    && entry.generation == active.generation
                    && entry.live()
            })
        };
        if !still_live {
            return Ok(());
        }
        tokio::select! {
            _ = active.sender.cancellation.cancelled() => {
                return Err("orchestration turn cancelled".to_owned());
            }
            _ = notified.as_mut() => {}
        }
    }
}
