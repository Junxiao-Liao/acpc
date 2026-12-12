use std::path::PathBuf;
use std::sync::Arc;

use acpc_protocol::events::Event;
use tokio::sync::{Mutex, mpsc};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::approvals::DecisionBroker;
use crate::live_session::handle::{Admission, Shared};
use crate::live_session::switch_driver;
use crate::live_session::switch_request::{ModelRequest, SwitchRequest};
use crate::local_events::LocalEventStore;
use crate::orchestration::{OrchestrationConfig, OrchestrationSession};
use crate::registry::ActiveOrchestration;
use crate::session::Session;
use crate::turn_queue::{TurnOutcome, TurnQueue};

pub(super) struct DriverInput {
    pub store: LocalEventStore,
    pub logical_session_id: Uuid,
    pub local_cwd: Option<PathBuf>,
    pub queue: TurnQueue,
    pub broker: DecisionBroker,
    pub shared: Shared,
    pub switches: mpsc::Receiver<SwitchRequest>,
    pub models: mpsc::Receiver<ModelRequest>,
}

pub(super) async fn run(mut session: Session, mut input: DriverInput) {
    let mut orch_session = OrchestrationSession::default();
    let mut last_orch: Option<ActiveOrchestration> = None;
    let result = drive(&mut session, &mut input, &mut orch_session, &mut last_orch).await;
    close_admission(&input.shared.admission, &input.shared.cancellation).await;
    if result.is_err() {
        let _ = input.broker.cancel_pending().await;
    }
    let _ = input.queue.discard_waiting().await;
    orch_session.shutdown().await;
    session.shutdown().await;
}

async fn drive(
    session: &mut Session,
    input: &mut DriverInput,
    orch_session: &mut OrchestrationSession,
    last_orch: &mut Option<ActiveOrchestration>,
) -> anyhow::Result<()> {
    loop {
        if input.shared.cancellation.is_cancelled() {
            return Ok(());
        }
        let turn = match input.queue.begin_next().await {
            Ok(Some(turn)) => turn,
            Ok(None) => {
                tokio::select! {
                    _ = input.shared.notify.notified() => {}
                    _ = input.shared.cancellation.cancelled() => return Ok(()),
                    Some(request) = input.switches.recv() => {
                        let old = std::mem::take(orch_session);
                        old.shutdown().await;
                        *last_orch = None;
                        switch_driver::switch(
                            session,
                            &input.store,
                            input.logical_session_id,
                            &input.shared,
                            request,
                        )
                        .await;
                    }
                    Some(request) = input.models.recv() => {
                        let result = session.set_model(&request.model_id).await;
                        if result.is_ok() {
                            *input.shared.controls.write().await = session.controls().clone();
                        }
                        let _ = request.reply.send(result);
                    }
                }
                continue;
            }
            Err(error) => return Err(error),
        };
        execute_turn(session, input, orch_session, last_orch, turn).await?;
    }
}

async fn run_orchestrated(
    session: &mut Session,
    orch_session: &mut OrchestrationSession,
    registry: &crate::registry::Registry,
    local_cwd: &std::path::Path,
    active: &ActiveOrchestration,
    text: &str,
    input: &DriverInput,
) -> anyhow::Result<()> {
    orch_session
        .run_turn_to_store(
            session,
            OrchestrationConfig {
                registry,
                local_cwd,
                middle: active.middle.as_deref(),
                middle_model: active.middle_model.as_deref(),
                worker: &active.worker,
                worker_model: active.worker_model.as_deref(),
            },
            text,
            &input.store,
            input.logical_session_id,
        )
        .await
}

async fn execute_turn(
    session: &mut Session,
    input: &DriverInput,
    orch_session: &mut OrchestrationSession,
    last_orch: &mut Option<ActiveOrchestration>,
    turn: crate::turn_queue::QueuedTurn,
) -> anyhow::Result<()> {
    if let Some(local_cwd) = input.local_cwd.as_deref()
        && let Ok(settings) = input.store.load_settings().await
        && settings.allow_automated_workers
        && let Some(active) = settings.active_orchestration()
        && let Ok(registry) = input.store.load_registry().await
    {
        if last_orch.as_ref() != Some(&active) {
            let old = std::mem::take(orch_session);
            old.shutdown().await;
            *last_orch = Some(active.clone());
        }
        let result = run_orchestrated(
            session,
            orch_session,
            &registry,
            local_cwd,
            &active,
            &turn.text,
            input,
        )
        .await;
        *input.shared.controls.write().await = session.controls().clone();
        return match result {
            Ok(()) => input.queue.finish(turn.id, TurnOutcome::Finished).await,
            Err(error) => {
                let _ = input.queue.finish(turn.id, TurnOutcome::Failed).await;
                Err(error)
            }
        };
    }

    if last_orch.take().is_some() {
        let old = std::mem::take(orch_session);
        old.shutdown().await;
    }

    let result = {
        let update_store = input.store.clone();
        let controls_lock = Arc::clone(&input.shared.controls);
        let logical_session_id = input.logical_session_id;
        let prompt = session.prompt_controlled(
            &turn.text,
            Some(&input.broker),
            turn.cancellation.clone(),
            async move |update| -> anyhow::Result<()> {
                let kind = update
                    .get("sessionUpdate")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("");
                if matches!(
                    kind,
                    "available_commands_update" | "current_model_update" | "config_option_update"
                ) {
                    controls_lock.write().await.apply_session_update(&update);
                }
                update_store
                    .append(logical_session_id, Event::AgentUpdate { update })
                    .await?;
                Ok(())
            },
        );
        tokio::pin!(prompt);
        let selected = tokio::select! {
            result = &mut prompt => Some(result),
            _ = input.shared.cancellation.cancelled() => None,
        };
        match selected {
            Some(result) => result,
            None => {
                if input.queue.cancel_active(turn.id).await.is_err() {
                    turn.cancellation.cancel();
                }
                prompt.await
            }
        }
    };
    *input.shared.controls.write().await = session.controls().clone();
    match result {
        Ok(outcome) => input.queue.finish(turn.id, outcome).await,
        Err(error) => {
            let _ = input.queue.finish(turn.id, TurnOutcome::Failed).await;
            Err(error)
        }
    }
}

async fn close_admission(admission: &Arc<Mutex<Admission>>, cancellation: &CancellationToken) {
    let mut admission = admission.lock().await;
    admission.closed = true;
    cancellation.cancel();
}
