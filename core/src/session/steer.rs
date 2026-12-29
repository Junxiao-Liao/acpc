use super::{
    Instant, Peer, STEER_RESPONSE_TIMEOUT, SteerOutcome, Value, VecDeque, json, mpsc, rpc,
};

pub(super) struct SteerState {
    inflight: Option<(Value, String, Instant)>,
    waiting: VecDeque<String>,
    immediate_ack: bool,
    method: &'static str,
}

impl SteerState {
    pub(super) fn new(immediate_ack: bool, method: &'static str) -> Self {
        Self {
            inflight: None,
            waiting: VecDeque::new(),
            immediate_ack,
            method,
        }
    }

    pub(super) fn deadline(&self) -> Option<Instant> {
        self.inflight.as_ref().map(|(_, _, deadline)| *deadline)
    }

    pub(super) fn matches_response(&self, id: &Value) -> bool {
        self.inflight
            .as_ref()
            .is_some_and(|(expected, _, _)| expected == id)
    }

    pub(super) async fn submit(
        &mut self,
        peer: &mut Peer,
        session_id: &str,
        text: String,
        sender: Option<&mpsc::UnboundedSender<SteerOutcome>>,
    ) {
        if !self.immediate_ack && self.inflight.is_some() {
            self.waiting.push_back(text);
            return;
        }
        self.start_or_report(peer, session_id, text, sender).await;
    }

    pub(super) async fn expire(
        &mut self,
        peer: &mut Peer,
        session_id: &str,
        sender: Option<&mpsc::UnboundedSender<SteerOutcome>>,
    ) {
        let Some((_, text, _)) = self.inflight.take() else {
            return;
        };
        report_steer(sender, SteerOutcome::Rejected(text));
        self.start_waiting(peer, session_id, sender).await;
    }

    pub(super) async fn finish_response(
        &mut self,
        peer: &mut Peer,
        session_id: &str,
        outcome: &Result<Value, rpc::RpcError>,
        sender: Option<&mpsc::UnboundedSender<SteerOutcome>>,
    ) {
        let Some((_, text, _)) = self.inflight.take() else {
            return;
        };
        let accepted = outcome
            .as_ref()
            .ok()
            .and_then(|result| result.get("accepted"))
            .and_then(Value::as_bool)
            == Some(true)
            && outcome
                .as_ref()
                .ok()
                .and_then(|result| result.get("mode"))
                .and_then(Value::as_str)
                == Some("steered");
        let idle = outcome
            .as_ref()
            .ok()
            .and_then(|result| result.get("mode"))
            .and_then(Value::as_str)
            == Some("idle");
        if accepted {
            report_steer(sender, SteerOutcome::Accepted(text));
        } else if idle {
            report_steer(sender, SteerOutcome::Idle(text));
        } else {
            report_steer(sender, SteerOutcome::Rejected(text));
        }
        self.start_waiting(peer, session_id, sender).await;
    }

    pub(super) fn drain_pending(
        &mut self,
        sender: Option<&mpsc::UnboundedSender<SteerOutcome>>,
    ) {
        if let Some((_, text, _)) = self.inflight.take() {
            report_steer(sender, SteerOutcome::Idle(text));
        }
        while let Some(text) = self.waiting.pop_front() {
            report_steer(sender, SteerOutcome::Idle(text));
        }
    }

    async fn start_waiting(
        &mut self,
        peer: &mut Peer,
        session_id: &str,
        sender: Option<&mpsc::UnboundedSender<SteerOutcome>>,
    ) {
        if let Some(next) = self.waiting.pop_front() {
            self.start_or_report(peer, session_id, next, sender).await;
        }
    }

    async fn start_or_report(
        &mut self,
        peer: &mut Peer,
        session_id: &str,
        text: String,
        sender: Option<&mpsc::UnboundedSender<SteerOutcome>>,
    ) {
        match start_steer_request(peer, session_id, &text, self.method).await {
            Ok(id) if self.immediate_ack => {
                let _ = id;
                report_steer(sender, SteerOutcome::Accepted(text));
            }
            Ok(id) => {
                self.inflight = Some((
                    Value::from(id),
                    text,
                    Instant::now() + STEER_RESPONSE_TIMEOUT,
                ));
            }
            Err(_) => report_steer(sender, SteerOutcome::Rejected(text)),
        }
    }
}

pub(super) async fn start_steer_request(
    peer: &mut Peer,
    session_id: &str,
    text: &str,
    method: &str,
) -> anyhow::Result<u64> {
    peer.start_request(
        method,
        json!({
            "sessionId": session_id,
            "prompt": [{"type":"text","text":text}],
        }),
    )
    .await
}

pub(super) fn report_steer(
    sender: Option<&mpsc::UnboundedSender<SteerOutcome>>,
    outcome: SteerOutcome,
) {
    if let Some(sender) = sender {
        let _ = sender.send(outcome);
    }
}
