use crate::orchestration::assignment::DecisionWait;
use acpc_protocol::orchestration::FailureKind;

use super::{
    DecisionBroker, Failure, Instant, PROMPT_CANCEL_SEND_TIMED_OUT, PROMPT_CANCEL_TIMED_OUT, Peer,
    Value, json, oneshot, rpc, t, timeout_at,
};

pub(super) async fn send_cancellation(
    peer: &mut Peer,
    native_id: &str,
    broker: Option<&DecisionBroker>,
    deadline: Instant,
) -> anyhow::Result<()> {
    let cancel = rpc::notification("session/cancel", &json!({"sessionId": native_id}));
    match timeout_at(deadline, peer.send(cancel)).await {
        Ok(Ok(())) => {}
        Ok(Err(error)) => return Err(error),
        Err(_) => {
            return Err(Failure::error(
                FailureKind::TimedOut,
                t!(PROMPT_CANCEL_SEND_TIMED_OUT).to_string(),
            ));
        }
    }
    if let Some(broker) = broker {
        timeout_at(deadline, broker.cancel_pending())
            .await
            .map_err(|_| {
                Failure::error(
                    FailureKind::TimedOut,
                    t!(PROMPT_CANCEL_TIMED_OUT).to_string(),
                )
            })??;
    }
    Ok(())
}

pub(super) async fn wait_for_decision(
    response: oneshot::Receiver<Value>,
    turn: Option<DecisionWait>,
) -> anyhow::Result<Option<Value>> {
    let decision = response.await.ok();
    if let Some(turn) = turn {
        turn.over().await;
    }
    Ok(decision)
}
