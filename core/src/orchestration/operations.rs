use std::sync::Arc;

use uuid::Uuid;

use crate::orchestration::answer::redact_text;
use crate::orchestration::assignment::{
    finish_assignment, publish_assignment_start, publish_terminal, run_child_prompt, spawn_and_run,
};
use crate::orchestration::child::ChildSession;
use crate::orchestration::control::{
    ActiveContext, ChildSlot, ControlShared, RunningChild, WorkerInvocation,
};
use crate::orchestration::messages::bounded_report;
use crate::orchestration::worker_names::{
    child_meta, normalize_worker, remember_cancelled, reserve_child, running_slot,
    send_worker_error, unknown_worker_error,
};

fn sanitize_task(shared: &ControlShared, task: String) -> String {
    redact_text(
        &task,
        &[shared.token.clone(), shared.endpoint().location.clone()],
    )
}

pub(super) async fn spawn_subagent(
    shared: Arc<ControlShared>,
    active: ActiveContext,
    requested_worker: String,
    task: String,
) -> Result<String, String> {
    if active.sender.cancellation.is_cancelled() {
        return Err("orchestration turn cancelled".to_owned());
    }
    let task = sanitize_task(&shared, task);
    if task.trim().is_empty() {
        return Err("spawn_subagent requires a nonempty task".to_owned());
    }
    if task.len() > 4096 {
        return Err("spawn_subagent task exceeds the 4096 byte limit".to_owned());
    }
    let projection_id = Uuid::new_v4().to_string();
    let assignment_token = active.sender.cancellation.child_token();
    let completion = Arc::new(tokio::sync::Mutex::new(()));
    let _completion_guard = completion.clone().lock_owned().await;
    let running = RunningChild {
        cancellation: assignment_token.clone(),
        completion,
        cancellation_notified: false,
    };
    let (worker, spawn_seq) = reserve_child(&shared, &requested_worker, running).await?;
    let renamed = worker != requested_worker.trim();
    let outcome = spawn_and_run(
        &active,
        worker.clone(),
        spawn_seq,
        projection_id,
        task,
        assignment_token,
    )
    .await;
    match outcome {
        Ok((report, child)) => {
            let report = if renamed {
                bounded_report(&format!("Spawned as worker '{worker}'.\n\n{report}"))
            } else {
                report
            };
            let shutdown_child = {
                let mut state = shared.state.lock().await;
                if state.shutting_down {
                    Some(child)
                } else {
                    state
                        .children
                        .insert(worker, ChildSlot::Idle(Box::new(child)));
                    None
                }
            };
            if let Some(child) = shutdown_child {
                child.shutdown().await;
            }
            Ok(report)
        }
        Err(error) => {
            shared.state.lock().await.children.remove(&worker);
            Err(error)
        }
    }
}

pub(super) async fn send_subagent(
    shared: Arc<ControlShared>,
    active: ActiveContext,
    requested_worker: String,
    task: String,
) -> Result<String, String> {
    if active.sender.cancellation.is_cancelled() {
        return Err("orchestration turn cancelled".to_owned());
    }
    let task = sanitize_task(&shared, task);
    if task.trim().is_empty() {
        return Err("send_subagent requires a nonempty task".to_owned());
    }
    if task.len() > 4096 {
        return Err("send_subagent task exceeds the 4096 byte limit".to_owned());
    }
    let worker = normalize_worker(&requested_worker);
    let assignment_token = active.sender.cancellation.child_token();
    let completion = Arc::new(tokio::sync::Mutex::new(()));
    let _completion_guard = completion.clone().lock_owned().await;
    let child = {
        let mut state = shared.state.lock().await;
        if state.shutting_down {
            None
        } else {
            match state.children.get_mut(&worker) {
                Some(slot @ ChildSlot::Idle(_)) => {
                    let running = match slot {
                        ChildSlot::Idle(_) => {
                            running_slot(assignment_token.clone(), completion.clone())
                        }
                        _ => unreachable!("idle child checked"),
                    };
                    let child = match std::mem::replace(slot, ChildSlot::Running(running)) {
                        ChildSlot::Idle(child) => child,
                        _ => unreachable!("idle child checked"),
                    };
                    Some(child)
                }
                _ => None,
            }
        }
    };
    let Some(mut child) = child else {
        return Err(send_worker_error(&shared, &worker).await);
    };
    if let Err(error) = publish_assignment_start(&active, &child, &task).await {
        if assignment_token.is_cancelled() {
            let meta = child_meta(&child);
            let projection_id = child.projection_id.clone();
            let wire_cwd = child.wire_cwd.clone();
            child.shutdown().await;
            let _ = publish_terminal(
                &active.sender,
                &active.scope,
                &meta,
                &projection_id,
                &worker,
                &wire_cwd,
                "cancelled",
                "worker cancelled",
            )
            .await;
        } else {
            child.shutdown().await;
        }
        shared.state.lock().await.children.remove(&worker);
        return Err(error);
    }
    let result = run_child_prompt(&mut child, &active, &task, assignment_token.clone()).await;
    let report =
        match finish_assignment(*child, worker.clone(), result, &active, &assignment_token).await {
            Ok(report) => report,
            Err(error) => {
                shared.state.lock().await.children.remove(&worker);
                return Err(error);
            }
        };
    let mut shutdown_child = None;
    {
        let mut state = shared.state.lock().await;
        match report.1 {
            Some(child) if !state.shutting_down => {
                state
                    .children
                    .insert(worker, ChildSlot::Idle(Box::new(child)));
            }
            Some(child) => shutdown_child = Some(child),
            None => {
                state.children.remove(&worker);
            }
        }
    }
    if let Some(child) = shutdown_child {
        child.shutdown().await;
    }
    report.0
}

pub(super) async fn cancel_subagent(
    shared: Arc<ControlShared>,
    active: ActiveContext,
    requested_worker: String,
) -> Result<String, String> {
    let worker = normalize_worker(&requested_worker);
    enum Cancellation {
        Idle(Box<ChildSession>),
        Running {
            running: RunningChild,
            already_notified: bool,
        },
    }
    let cancellation = {
        let mut state = shared.state.lock().await;
        match state.children.get_mut(&worker) {
            Some(ChildSlot::Idle(_)) => {
                state.children.remove(&worker).and_then(|slot| match slot {
                    ChildSlot::Idle(child) => Some(Cancellation::Idle(child)),
                    _ => None,
                })
            }
            Some(ChildSlot::Running(running)) => {
                let already_notified = running.cancellation_notified;
                running.cancellation_notified = true;
                Some(Cancellation::Running {
                    running: running.clone(),
                    already_notified,
                })
            }
            None => None,
        }
    };
    let Some(cancellation) = cancellation else {
        let state = shared.state.lock().await;
        if state
            .cancelled_workers
            .iter()
            .any(|cancelled| cancelled == &worker)
        {
            return Ok(format!("worker '{worker}' already cancelled"));
        }
        drop(state);
        return Err(unknown_worker_error(&shared, &worker).await);
    };
    {
        let mut state = shared.state.lock().await;
        remember_cancelled(&mut state, &worker);
    }
    let mut completion_text = format!("worker '{worker}' cancelled");
    match cancellation {
        Cancellation::Idle(child) => {
            let meta = child_meta(&child);
            let projection_id = child.projection_id.clone();
            let wire_cwd = child.wire_cwd.clone();
            child.shutdown().await;
            publish_terminal(
                &active.sender,
                &active.scope,
                &meta,
                &projection_id,
                &worker,
                &wire_cwd,
                "cancelled",
                "worker cancelled",
            )
            .await?;
        }
        Cancellation::Running {
            running,
            already_notified,
        } => {
            if !already_notified {
                running.cancellation.cancel();
            }
            drop(running.completion.lock().await);
            let idle = {
                let mut state = shared.state.lock().await;
                match state.children.get(&worker) {
                    Some(ChildSlot::Idle(_)) => {
                        state.children.remove(&worker).and_then(|slot| match slot {
                            ChildSlot::Idle(child) => Some(child),
                            _ => None,
                        })
                    }
                    _ => None,
                }
            };
            if let Some(child) = idle {
                let meta = crate::orchestration::worker_names::child_meta(&child);
                let projection_id = child.projection_id.clone();
                let wire_cwd = child.wire_cwd.clone();
                child.shutdown().await;
                publish_terminal(
                    &active.sender,
                    &active.scope,
                    &meta,
                    &projection_id,
                    &worker,
                    &wire_cwd,
                    "cancelled",
                    "worker cancelled",
                )
                .await?;
            }
            if already_notified {
                completion_text = format!("worker '{worker}' cancellation already requested");
            }
        }
    }
    Ok(completion_text)
}

pub(super) async fn invoke_batch(
    shared: Arc<ControlShared>,
    actions: Vec<WorkerInvocation>,
) -> Vec<(String, String, bool)> {
    let outcomes = futures_util::future::join_all(actions.into_iter().map(|action| {
        let shared = Arc::clone(&shared);
        async move {
            let worker = match &action {
                WorkerInvocation::Spawn { worker, .. } | WorkerInvocation::Send { worker, .. } => {
                    worker.clone()
                }
                WorkerInvocation::Cancel { worker } => worker.clone(),
            };
            (worker, shared.invoke(action).await)
        }
    }))
    .await;
    outcomes
        .into_iter()
        .map(|(worker, result)| match result {
            Ok(text) => (worker, text, true),
            Err(text) => (worker, text, false),
        })
        .collect()
}
