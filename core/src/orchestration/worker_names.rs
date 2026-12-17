use crate::orchestration::child::ChildSession;
use crate::orchestration::control::{ChildSlot, ControlShared, MAX_CHILDREN, RunningChild};
use crate::orchestration::projection::{ProjectionMeta, ProjectionSender};

pub(super) async fn reserve_child(
    shared: &ControlShared,
    requested: &str,
    running: RunningChild,
) -> Result<(String, u64), String> {
    let mut state = shared.state.lock().await;
    if state.shutting_down {
        return Err("subagent control is shutting down".to_owned());
    }
    if state.children.len() >= MAX_CHILDREN {
        return Err(format!(
            "subagent limit reached ({MAX_CHILDREN}); cancel or reuse an active worker"
        ));
    }
    let base = normalize_worker(requested);
    let mut worker = base.clone();
    for index in 2..=MAX_CHILDREN {
        if !state.children.contains_key(&worker) {
            break;
        }
        let suffix = format!("-{index}");
        let prefix_len = 32usize.saturating_sub(suffix.len());
        let prefix = base.chars().take(prefix_len).collect::<String>();
        worker = format!("{prefix}{suffix}");
    }
    if state.children.contains_key(&worker) {
        return Err(format!("worker name '{base}' is already in use"));
    }
    state
        .cancelled_workers
        .retain(|cancelled| cancelled != &worker);
    state.next_spawn_seq += 1;
    let seq = state.next_spawn_seq;
    state
        .children
        .insert(worker.clone(), ChildSlot::Running(running));
    Ok((worker, seq))
}

pub(super) async fn unknown_worker_error(shared: &ControlShared, worker: &str) -> String {
    let state = shared.state.lock().await;
    let mut names = state.children.keys().cloned().collect::<Vec<_>>();
    names.sort();
    if names.is_empty() {
        format!("unknown worker '{worker}'; no subagents are active")
    } else {
        format!(
            "unknown worker '{worker}'; active workers: {}",
            names.join(", ")
        )
    }
}

pub(super) async fn send_worker_error(shared: &ControlShared, worker: &str) -> String {
    let state = shared.state.lock().await;
    if matches!(state.children.get(worker), Some(ChildSlot::Running(_))) {
        return format!(
            "worker '{worker}' is still running; wait for its report or cancel it before sending follow-up work"
        );
    }
    drop(state);
    unknown_worker_error(shared, worker).await
}

pub(super) fn running_slot(
    cancellation: tokio_util::sync::CancellationToken,
    completion: std::sync::Arc<tokio::sync::Mutex<()>>,
) -> RunningChild {
    RunningChild {
        cancellation,
        completion,
        cancellation_notified: false,
    }
}

pub(super) fn child_meta(child: &ChildSession) -> ProjectionMeta {
    ProjectionMeta::child(
        &child.parent_scope,
        child.tier,
        &child.worker_name,
        child.spawn_seq,
    )
    .with_execution(
        &child.harness_id,
        child.model_id.as_deref(),
        child.effort.as_deref(),
    )
}

pub(super) fn stop_reason(sender: &ProjectionSender) -> &'static str {
    if sender.cancellation.is_cancelled() {
        "cancelled"
    } else {
        "error"
    }
}

pub(super) fn remember_cancelled(
    state: &mut crate::orchestration::control::ControlState,
    worker: &str,
) {
    state
        .cancelled_workers
        .retain(|cancelled| cancelled != worker);
    state.cancelled_workers.push(worker.to_owned());
    while state.cancelled_workers.len() > 32 {
        state.cancelled_workers.remove(0);
    }
}

pub(super) fn normalize_worker(requested: &str) -> String {
    let mut normalized = String::new();
    let mut last_dash = false;
    for character in requested.trim().chars() {
        let character = if character.is_whitespace() || character == '_' {
            '-'
        } else {
            character
        };
        if character.is_ascii_alphanumeric() {
            normalized.extend(character.to_lowercase());
            last_dash = false;
        } else if character == '-' && !last_dash && !normalized.is_empty() {
            normalized.push('-');
            last_dash = true;
        }
    }
    while normalized.ends_with('-') {
        normalized.pop();
    }
    if normalized.is_empty() {
        return "worker".to_owned();
    }
    let mut normalized = normalized.chars().take(32).collect::<String>();
    while normalized.ends_with('-') {
        normalized.pop();
    }
    if normalized.is_empty() {
        "worker".to_owned()
    } else {
        normalized
    }
}
