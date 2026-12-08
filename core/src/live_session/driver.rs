use std::sync::Arc;

use tokio::sync::Mutex;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::approvals::DecisionBroker;
use crate::live_session::handle::{Admission, Shared};
use crate::local_events::LocalEventStore;
use crate::session::Session;
use crate::turn_queue::{TurnOutcome, TurnQueue};
use acpc_protocol::events::Event;

pub(crate) async fn run(
    mut session: Session,
    store: LocalEventStore,
    logical_session_id: Uuid,
    queue: TurnQueue,
    broker: DecisionBroker,
    shared: Shared,
) {
    let result = drive(
        &mut session,
        &store,
        logical_session_id,
        &queue,
        &broker,
        &shared,
    )
    .await;
    close_admission(&shared.admission, &shared.cancellation).await;
    if result.is_err() {
        let _ = broker.cancel_pending().await;
    }
    let _ = queue.discard_waiting().await;
    session.shutdown().await;
}

async fn drive(
    session: &mut Session,
    store: &LocalEventStore,
    logical_session_id: Uuid,
    queue: &TurnQueue,
    broker: &DecisionBroker,
    shared: &Shared,
) -> anyhow::Result<()> {
    loop {
        if shared.cancellation.is_cancelled() {
            return Ok(());
        }
        let turn = match queue.begin_next().await {
            Ok(Some(turn)) => turn,
            Ok(None) => {
                tokio::select! {
                    _ = shared.notify.notified() => {}
                    _ = shared.cancellation.cancelled() => return Ok(()),
                }
                continue;
            }
            Err(error) => return Err(error),
        };
        execute_turn(
            session,
            store,
            logical_session_id,
            queue,
            broker,
            shared,
            turn,
        )
        .await?;
    }
}

async fn execute_turn(
    session: &mut Session,
    store: &LocalEventStore,
    logical_session_id: Uuid,
    queue: &TurnQueue,
    broker: &DecisionBroker,
    shared: &Shared,
    turn: crate::turn_queue::QueuedTurn,
) -> anyhow::Result<()> {
    let update_store = store.clone();
    let prompt = session.prompt_controlled(
        &turn.text,
        Some(broker),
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
        _ = shared.cancellation.cancelled() => None,
    };
    let result = match selected {
        Some(result) => result,
        None => {
            if queue.cancel_active(turn.id).await.is_err() {
                turn.cancellation.cancel();
            }
            prompt.await
        }
    };
    match result {
        Ok(outcome) => queue.finish(turn.id, outcome).await,
        Err(error) => {
            let _ = queue.finish(turn.id, TurnOutcome::Failed).await;
            Err(error)
        }
    }
}

async fn close_admission(admission: &Arc<Mutex<Admission>>, cancellation: &CancellationToken) {
    let mut admission = admission.lock().await;
    admission.closed = true;
    cancellation.cancel();
}
