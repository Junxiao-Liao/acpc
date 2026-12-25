use std::ops::ControlFlow;
use std::sync::Arc;
use std::time::Duration;

use acpc_core::{EventSubscription, LocalEventStore, encode_bridge_message};
use acpc_protocol::events::{Event, SessionEvent};
use acpc_protocol::remote_work::{
    BridgeClientMessage, BridgeServerMessage, DEEP_RESEARCH_CAPABILITY,
};
use anyhow::anyhow;
use futures_util::stream::SplitSink;
use futures_util::{SinkExt, StreamExt};
use rust_i18n::t;
use tokio::net::TcpStream;
use tokio::sync::{mpsc, watch};
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::{Error as WebSocketError, Message};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::controller::{BridgeReplyChannel, parse_bridge_request};
use super::remote_bridge::{BridgeCommand, BridgeRegistration, BridgeStatus, error_payload};
use crate::remote_host::validate_origin;
use crate::strings::bridge;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

type BridgeStream = WebSocketStream<MaybeTlsStream<TcpStream>>;
type BridgeSink<'a> = SplitSink<&'a mut BridgeStream, Message>;

pub(super) struct BridgeConnection {
    pub registration: BridgeRegistration,
    pub store: LocalEventStore,
    pub commands: mpsc::Sender<BridgeCommand>,
    pub replies: mpsc::Sender<BridgeClientMessage>,
    pub outgoing: mpsc::Receiver<BridgeClientMessage>,
    pub status: watch::Sender<BridgeStatus>,
    pub cancel: CancellationToken,
}

enum ConnectionEnd {
    Cancelled,
    ClosedByHost,
    Lost,
}

enum ConnectFailure {
    TokenRefused,
    Retryable(String),
}

enum ConnectionInput {
    Cancelled,
    Outgoing(BridgeClientMessage),
    Events(anyhow::Result<Arc<[SessionEvent]>>),
    HeartbeatDue,
    Frame(Option<Result<Message, WebSocketError>>),
}

impl BridgeConnection {
    pub(super) async fn run(mut self) {
        let mut delay = Duration::ZERO;
        while let Some((mut stream, mut subscription)) = self.connect(delay).await {
            self.status.send_replace(BridgeStatus::Connected);
            match self.serve(&mut stream, &mut subscription).await {
                ConnectionEnd::Cancelled => return,
                ConnectionEnd::ClosedByHost => {
                    self.status.send_replace(BridgeStatus::Closed);
                    return;
                }
                ConnectionEnd::Lost => {
                    self.status.send_replace(BridgeStatus::Reconnecting);
                    delay = reconnect_delay(0);
                }
            }
        }
    }

    async fn connect(&self, first_delay: Duration) -> Option<(BridgeStream, EventSubscription)> {
        let mut delay = first_delay;
        let mut failed_attempts = 0_u32;
        loop {
            let opening = Box::pin(async {
                tokio::time::sleep(delay).await;
                within_limit(open_stream(&self.registration)).await
            });
            let session = match self.cancel.run_until_cancelled(opening).await? {
                Ok(stream) => Box::pin(self.register(stream)).await,
                Err(failure) => Err(failure),
            };
            match session {
                Ok(session) => return Some(session),
                Err(ConnectFailure::TokenRefused) => {
                    self.status.send_replace(BridgeStatus::AuthFailed);
                    return None;
                }
                Err(ConnectFailure::Retryable(reason)) => self.report_first_failure(reason),
            }
            failed_attempts = failed_attempts.saturating_add(1);
            delay = reconnect_delay(failed_attempts);
        }
    }

    async fn register(
        &self,
        mut stream: BridgeStream,
    ) -> Result<(BridgeStream, EventSubscription), ConnectFailure> {
        let resume_seq = within_limit(register_session(&mut stream, &self.registration)).await?;
        let subscription = self
            .store
            .subscribe(self.registration.logical_session_id, resume_seq)
            .await
            .map_err(retryable)?;
        Ok((stream, subscription))
    }

    fn report_first_failure(&self, reason: String) {
        self.status.send_if_modified(|status| {
            let first = *status == BridgeStatus::Connecting;
            if first {
                *status = BridgeStatus::CannotConnect(reason);
            }
            first
        });
    }

    async fn serve(
        &mut self,
        stream: &mut BridgeStream,
        subscription: &mut EventSubscription,
    ) -> ConnectionEnd {
        let (mut sink, mut source) = stream.split();
        let mut heartbeat = tokio::time::interval(Duration::from_secs(20));
        heartbeat.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            let input = tokio::select! {
                _ = self.cancel.cancelled() => ConnectionInput::Cancelled,
                Some(message) = self.outgoing.recv() => ConnectionInput::Outgoing(message),
                batch = subscription.next_batch() => ConnectionInput::Events(batch),
                _ = heartbeat.tick() => ConnectionInput::HeartbeatDue,
                frame = source.next() => ConnectionInput::Frame(frame),
            };
            let flow = match input {
                ConnectionInput::Cancelled => close_connection(&mut sink).await,
                ConnectionInput::Outgoing(message) => {
                    self.forward_outgoing(&mut sink, &message).await
                }
                ConnectionInput::Events(batch) => self.forward_events(&mut sink, batch).await,
                ConnectionInput::HeartbeatDue => {
                    send_packet(&mut sink, &BridgeClientMessage::Heartbeat).await
                }
                ConnectionInput::Frame(frame) => self.receive_frame(&mut sink, frame).await,
            };
            if let ControlFlow::Break(end) = flow {
                return end;
            }
        }
    }

    async fn forward_outgoing(
        &mut self,
        sink: &mut BridgeSink<'_>,
        message: &BridgeClientMessage,
    ) -> ControlFlow<ConnectionEnd> {
        if let BridgeClientMessage::Controls { controls } = message {
            self.registration.controls = controls.clone();
        }
        send_packet(sink, message).await
    }

    async fn forward_events(
        &mut self,
        sink: &mut BridgeSink<'_>,
        batch: anyhow::Result<Arc<[SessionEvent]>>,
    ) -> ControlFlow<ConnectionEnd> {
        let Ok(batch) = batch else {
            return ControlFlow::Break(ConnectionEnd::Lost);
        };
        for event in batch.iter() {
            apply_registration_event(&mut self.registration, event);
        }
        for event in batch.iter() {
            let packet = BridgeClientMessage::Event {
                event: event.clone(),
            };
            send_packet(sink, &packet).await?;
        }
        ControlFlow::Continue(())
    }

    async fn receive_frame(
        &self,
        sink: &mut BridgeSink<'_>,
        frame: Option<Result<Message, WebSocketError>>,
    ) -> ControlFlow<ConnectionEnd> {
        match frame {
            Some(Ok(Message::Text(text))) => {
                match serde_json::from_str::<BridgeServerMessage>(&text) {
                    Ok(message) => self.receive_message(message),
                    Err(_) => ControlFlow::Continue(()),
                }
            }
            Some(Ok(Message::Ping(payload))) => send_frame(sink, Message::Pong(payload)).await,
            Some(Ok(Message::Close(_)) | Err(_)) | None => ControlFlow::Break(ConnectionEnd::Lost),
            Some(Ok(_)) => ControlFlow::Continue(()),
        }
    }

    fn receive_message(&self, message: BridgeServerMessage) -> ControlFlow<ConnectionEnd> {
        if matches!(message, BridgeServerMessage::Close) {
            return ControlFlow::Break(ConnectionEnd::ClosedByHost);
        }
        match parse_bridge_request(message) {
            Some((request_id, action)) => self.queue_command(BridgeCommand {
                action,
                reply: BridgeReplyChannel {
                    sender: self.replies.clone(),
                    request_id,
                },
            }),
            None => ControlFlow::Continue(()),
        }
    }

    fn queue_command(&self, command: BridgeCommand) -> ControlFlow<ConnectionEnd> {
        match self.commands.try_send(command) {
            Ok(()) => ControlFlow::Continue(()),
            Err(mpsc::error::TrySendError::Full(command)) => {
                let _ = self.replies.try_send(BridgeClientMessage::Response {
                    request_id: command.reply.request_id,
                    ok: false,
                    payload: error_payload(&t!(bridge::ERROR_COMMAND_QUEUE_FULL)),
                });
                ControlFlow::Continue(())
            }
            Err(mpsc::error::TrySendError::Closed(_)) => {
                ControlFlow::Break(ConnectionEnd::Cancelled)
            }
        }
    }
}

async fn within_limit<T>(
    step: impl Future<Output = Result<T, ConnectFailure>>,
) -> Result<T, ConnectFailure> {
    tokio::time::timeout(CONNECT_TIMEOUT, step)
        .await
        .unwrap_or_else(|_| {
            let seconds = CONNECT_TIMEOUT.as_secs();
            Err(retryable(t!(bridge::CONNECT_TIMED_OUT, seconds = seconds)))
        })
}

async fn open_stream(registration: &BridgeRegistration) -> Result<BridgeStream, ConnectFailure> {
    let request = connect_request(registration).map_err(retryable)?;
    match Box::pin(connect_async(request)).await {
        Ok((stream, _)) => Ok(stream),
        Err(error) if is_auth_failure(&error) => Err(ConnectFailure::TokenRefused),
        Err(error) => Err(retryable(error)),
    }
}

async fn register_session(
    stream: &mut BridgeStream,
    registration: &BridgeRegistration,
) -> Result<i64, ConnectFailure> {
    let register = serde_json::to_string(&register_message(registration)).map_err(retryable)?;
    stream
        .send(Message::Text(register.into()))
        .await
        .map_err(retryable)?;
    while let Some(Ok(frame)) = stream.next().await {
        if let Message::Text(text) = frame
            && let Ok(BridgeServerMessage::Registered { resume_seq, .. }) =
                serde_json::from_str(&text)
        {
            return Ok(resume_seq);
        }
    }
    Err(retryable(t!(bridge::SESSION_NOT_ACCEPTED)))
}

fn retryable(reason: impl std::fmt::Display) -> ConnectFailure {
    ConnectFailure::Retryable(reason.to_string())
}

pub(super) fn connect_request(
    registration: &BridgeRegistration,
) -> anyhow::Result<impl IntoClientRequest> {
    let origin = validate_origin(&registration.host_origin)?;
    let ws_url = if let Some(rest) = origin.strip_prefix("https://") {
        format!("wss://{rest}/api/remote-works/connect")
    } else if let Some(rest) = origin.strip_prefix("http://") {
        format!("ws://{rest}/api/remote-works/connect")
    } else {
        return Err(anyhow!(t!(bridge::UNSUPPORTED_SCHEME).to_string()));
    };
    let mut request = ws_url.into_client_request()?;
    let bearer = format!("Bearer {}", registration.bearer_token.trim());
    request.headers_mut().insert(
        "Authorization",
        HeaderValue::from_str(&bearer)
            .map_err(|_| anyhow!(t!(bridge::INVALID_TOKEN_HEADER).to_string()))?,
    );
    Ok(request)
}

fn is_auth_failure(error: &WebSocketError) -> bool {
    match error {
        WebSocketError::Http(response) => {
            let status = response.status().as_u16();
            status == 401 || status == 403
        }
        _ => false,
    }
}

fn register_message(registration: &BridgeRegistration) -> BridgeClientMessage {
    BridgeClientMessage::Register {
        id: registration.logical_session_id,
        title: registration.title.clone(),
        harness: registration.harness.clone(),
        cwd: registration.cwd.clone(),
        controls: registration.controls.clone(),
        capabilities: vec![
            "set_mode".to_owned(),
            "tiered_controls".to_owned(),
            "file_search".to_owned(),
            DEEP_RESEARCH_CAPABILITY.to_owned(),
        ],
    }
}

fn apply_registration_event(registration: &mut BridgeRegistration, event: &SessionEvent) {
    let root_id = registration.logical_session_id.to_string();
    match &event.event {
        Event::HarnessBound {
            harness_id,
            model_id,
            ..
        } => {
            if registration.harness != *harness_id {
                registration.controls.commands.clear();
            }
            registration.harness = harness_id.clone();
            registration.title = t!(bridge::WORK_TITLE, harness = harness_id.as_str()).into_owned();
            if let Some(model) = model_id {
                registration.controls.current_model = Some(model.clone());
            }
        }
        Event::AgentUpdate { update } => registration.controls.apply_session_update(update),
        Event::OrchestrationUpdate { session_id, update } if session_id == &root_id => {
            registration.controls.apply_session_update(update);
        }
        _ => {}
    }
}

fn reconnect_delay(attempt: u32) -> Duration {
    let base = 500_u64.saturating_mul(1_u64 << attempt.min(6)).min(15_000);
    let jitter_bound = (base / 2).min(1_000) + 1;
    let jitter = u64::try_from(Uuid::new_v4().as_u128() % u128::from(jitter_bound)).unwrap_or(0);
    Duration::from_millis(base + jitter)
}

async fn close_connection(sink: &mut BridgeSink<'_>) -> ControlFlow<ConnectionEnd> {
    let _ = send_bounded(sink, Message::Close(None)).await;
    ControlFlow::Break(ConnectionEnd::Cancelled)
}

async fn send_packet(
    sink: &mut BridgeSink<'_>,
    packet: &BridgeClientMessage,
) -> ControlFlow<ConnectionEnd> {
    match encode_bridge_message(packet) {
        Ok(text) => send_frame(sink, Message::Text(text.into())).await,
        Err(_) => ControlFlow::Break(ConnectionEnd::Lost),
    }
}

async fn send_frame(sink: &mut BridgeSink<'_>, frame: Message) -> ControlFlow<ConnectionEnd> {
    if send_bounded(sink, frame).await {
        ControlFlow::Continue(())
    } else {
        ControlFlow::Break(ConnectionEnd::Lost)
    }
}

async fn send_bounded(sink: &mut BridgeSink<'_>, frame: Message) -> bool {
    tokio::time::timeout(Duration::from_secs(5), sink.send(frame))
        .await
        .is_ok_and(|result| result.is_ok())
}
