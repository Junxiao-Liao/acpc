use std::sync::Arc;

use tokio::sync::{Mutex, mpsc};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::approvals::DecisionBroker;
use crate::live_session::handle::{Admission, Shared};
use crate::live_session::switch_driver;
use crate::live_session::switch_request::{ModelRequest, SwitchRequest};
use crate::local_events::LocalEventStore;
use crate::session::Session;
use crate::turn_queue::{TurnOutcome, TurnQueue};
use acpc_protocol::events::Event;

pub(super) struct DriverInput {
    pub store: LocalEventStore,
    pub logical_session_id: Uuid,
    pub queue: TurnQueue,
    pub broker: DecisionBroker,
    pub shared: Shared,
    pub switches: mpsc::Receiver<SwitchRequest>,
    pub models: mpsc::Receiver<ModelRequest>,
}

pub(super) async fn run(mut session: Session, mut input: DriverInput) {
    let result = drive(&mut session, &mut input).await;
    close_admission(&input.shared.admission, &input.shared.cancellation).await;
    if result.is_err() {
        let _ = input.broker.cancel_pending().await;
    }
    let _ = input.queue.discard_waiting().await;
    session.shutdown().await;
}

async fn drive(session: &mut Session, input: &mut DriverInput) -> anyhow::Result<()> {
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
        execute_turn(session, input, turn).await?;
    }
}

async fn execute_turn(
    session: &mut Session,
    input: &DriverInput,
    turn: crate::turn_queue::QueuedTurn,
) -> anyhow::Result<()> {
    let result = {
        let update_store = input.store.clone();
        let logical_session_id = input.logical_session_id;
        let prompt = session.prompt_controlled(
            &turn.text,
            Some(&input.broker),
            turn.cancellation.clone(),
            async move |update| -> anyhow::Result<()> {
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
