use super::{json, t, Peer, DecisionBroker, Instant, rpc, timeout_at, DriverError, PROMPT_CANCEL_SEND_TIMED_OUT, PROMPT_CANCEL_TIMED_OUT, oneshot, Value};

pub(super) async fn send_cancellation(
    peer: &mut Peer,
    native_id: &str,
    broker: Option<&DecisionBroker>,
    deadline: Instant,
) -> anyhow::Result<()> {
    let cancel = rpc::notification(
        "session/cancel",
        &json!({"sessionId": native_id}),
    );
    match timeout_at(deadline, peer.send(cancel)).await {
        Ok(Ok(())) => {}
        Ok(Err(error)) => return Err(error),
        Err(_) => {
            return Err(DriverError::turn_timeout(
                t!(PROMPT_CANCEL_SEND_TIMED_OUT).to_string(),
            ));
        }
    }
    if let Some(broker) = broker {
        timeout_at(deadline, broker.cancel_pending())
            .await
            .map_err(|_| DriverError::turn_timeout(t!(PROMPT_CANCEL_TIMED_OUT).to_string()))??;
    }
    Ok(())
}

pub(super) async fn wait_for_decision(response: oneshot::Receiver<Value>) -> anyhow::Result<Option<Value>> {
    Ok(response.await.ok())
}
