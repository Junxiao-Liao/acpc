use std::ops::ControlFlow;
use std::sync::Arc;
use std::time::Duration;

use acpc_core::{EventSubscription, LocalEventStore};
use acpc_protocol::events::{Event, SessionEvent};
use acpc_protocol::remote_work::{BridgeClientMessage, BridgeServerMessage};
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

use super::remote_bridge::{BridgeCommand, BridgeRegistration, BridgeStatus, error_payload};
use crate::remote_host::validate_origin;
use crate::strings::bridge;

pub(super) type BridgeStream = WebSocketStream<MaybeTlsStream<TcpStream>>;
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
    Stopped,
    Lost,
}

enum ConnectionInput {
    Cancelled,
    Outgoing(BridgeClientMessage),
    Events(anyhow::Result<Arc<[SessionEvent]>>),
    HeartbeatDue,
    Frame(Option<Result<Message, WebSocketError>>),
}

impl BridgeConnection {
    pub(super) async fn run(mut self, mut stream: BridgeStream) {
        loop {
            let end = self.serve(&mut stream).await;
            let _ = self.status.send(BridgeStatus::Reconnecting);
            if self.cancel.is_cancelled() || matches!(end, ConnectionEnd::Stopped) {
                return;
            }
            let Some(fresh) = self.reconnect().await else {
                return;
            };
            stream = fresh;
            let _ = self.status.send(BridgeStatus::Connected);
        }
    }

    async fn reconnect(&self) -> Option<BridgeStream> {
        let mut retry_attempt = 0_u32;
        loop {
            tokio::select! {
                _ = self.cancel.cancelled() => return None,
                _ = tokio::time::sleep(reconnect_delay(retry_attempt)) => {}
            }
            let request = connect_request(&self.registration).ok()?;
            match Box::pin(connect_async(request)).await {
                Ok((mut fresh, _)) => {
                    if register_stream(&mut fresh, &self.registration)
                        .await
                        .is_ok()
                    {
                        return Some(fresh);
                    }
                }
                Err(error) if is_auth_failure(&error) => {
                    let _ = self.status.send(BridgeStatus::AuthFailed);
                    return None;
                }
                Err(_) => {}
            }
            retry_attempt = retry_attempt.saturating_add(1);
        }
    }

    async fn serve(&mut self, stream: &mut BridgeStream) -> ConnectionEnd {
        let (mut sink, mut source) = stream.split();
        let mut subscription: Option<EventSubscription> = None;
        let mut heartbeat = tokio::time::interval(Duration::from_secs(20));
        heartbeat.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            let input = tokio::select! {
                _ = self.cancel.cancelled() => ConnectionInput::Cancelled,
                Some(message) = self.outgoing.recv() => ConnectionInput::Outgoing(message),
                batch = next_event_batch(&mut subscription) => ConnectionInput::Events(batch),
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
                ConnectionInput::Frame(frame) => {
                    self.receive_frame(&mut sink, &mut subscription, frame)
                        .await
                }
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
        subscription: &mut Option<EventSubscription>,
        frame: Option<Result<Message, WebSocketError>>,
    ) -> ControlFlow<ConnectionEnd> {
        match frame {
            Some(Ok(Message::Text(text))) => {
                match serde_json::from_str::<BridgeServerMessage>(&text) {
                    Ok(message) => self.receive_message(sink, subscription, message).await,
                    Err(_) => ControlFlow::Continue(()),
                }
            }
            Some(Ok(Message::Ping(payload))) => send_frame(sink, Message::Pong(payload)).await,
            Some(Ok(Message::Close(_)) | Err(_)) | None => ControlFlow::Break(ConnectionEnd::Lost),
            Some(Ok(_)) => ControlFlow::Continue(()),
        }
    }

    async fn receive_message(
        &self,
        sink: &mut BridgeSink<'_>,
        subscription: &mut Option<EventSubscription>,
        message: BridgeServerMessage,
    ) -> ControlFlow<ConnectionEnd> {
        match message {
            BridgeServerMessage::Close => ControlFlow::Break(ConnectionEnd::Stopped),
            BridgeServerMessage::Registered { resume_seq, .. } => {
                let session_id = self.registration.logical_session_id;
                match self.store.subscribe(session_id, resume_seq).await {
                    Ok(fresh) => {
                        *subscription = Some(fresh);
                        ControlFlow::Continue(())
                    }
                    Err(_) => close_connection(sink).await,
                }
            }
            message => self.queue_command(message),
        }
    }

    fn queue_command(&self, message: BridgeServerMessage) -> ControlFlow<ConnectionEnd> {
        let command = BridgeCommand {
            message,
            reply: self.replies.clone(),
        };
        match self.commands.try_send(command) {
            Ok(()) => ControlFlow::Continue(()),
            Err(mpsc::error::TrySendError::Full(command)) => {
                if let Some(request_id) = bridge_request_id(&command.message) {
                    let _ = self.replies.try_send(BridgeClientMessage::Response {
                        request_id,
                        ok: false,
                        payload: error_payload(&t!(bridge::ERROR_COMMAND_QUEUE_FULL)),
                    });
                }
                ControlFlow::Continue(())
            }
            Err(mpsc::error::TrySendError::Closed(_)) => ControlFlow::Break(ConnectionEnd::Stopped),
        }
    }
}

pub(super) async fn connect_registered(
    registration: &BridgeRegistration,
) -> anyhow::Result<BridgeStream> {
    let request = connect_request(registration)?;
    let (mut stream, _) = Box::pin(connect_async(request)).await?;
    register_stream(&mut stream, registration).await?;
    Ok(stream)
}

fn connect_request(registration: &BridgeRegistration) -> anyhow::Result<impl IntoClientRequest> {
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

async fn register_stream(
    stream: &mut BridgeStream,
    registration: &BridgeRegistration,
) -> anyhow::Result<()> {
    let register = BridgeClientMessage::Register {
        id: registration.logical_session_id,
        title: registration.title.clone(),
        harness: registration.harness.clone(),
        cwd: registration.cwd.clone(),
        controls: registration.controls.clone(),
        capabilities: vec![
            "set_mode".to_owned(),
            "tiered_controls".to_owned(),
            "file_search".to_owned(),
        ],
    };
    stream
        .send(Message::Text(serde_json::to_string(&register)?.into()))
        .await?;
    Ok(())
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

fn bridge_request_id(message: &BridgeServerMessage) -> Option<Uuid> {
    match message {
        BridgeServerMessage::SubmitPrompt { request_id, .. }
        | BridgeServerMessage::CancelTurn { request_id, .. }
        | BridgeServerMessage::ResolvePermission { request_id, .. }
        | BridgeServerMessage::ResolveForm { request_id, .. }
        | BridgeServerMessage::GetForm { request_id, .. }
        | BridgeServerMessage::SwitchHarness { request_id, .. }
        | BridgeServerMessage::SetModel { request_id, .. }
        | BridgeServerMessage::SetThoughtLevel { request_id, .. }
        | BridgeServerMessage::SetMode { request_id, .. }
        | BridgeServerMessage::SearchFiles { request_id, .. } => Some(*request_id),
        BridgeServerMessage::Registered { .. } | BridgeServerMessage::Close => None,
    }
}

fn reconnect_delay(attempt: u32) -> Duration {
    let base = 500_u64.saturating_mul(1_u64 << attempt.min(6)).min(15_000);
    let jitter_bound = (base / 2).min(1_000) + 1;
    let jitter = u64::try_from(Uuid::new_v4().as_u128() % u128::from(jitter_bound)).unwrap_or(0);
    Duration::from_millis(base + jitter)
}

async fn next_event_batch(
    subscription: &mut Option<EventSubscription>,
) -> anyhow::Result<Arc<[SessionEvent]>> {
    match subscription {
        Some(active) => active.next_batch().await,
        None => std::future::pending().await,
    }
}

async fn close_connection(sink: &mut BridgeSink<'_>) -> ControlFlow<ConnectionEnd> {
    let _ = send_bounded(sink, Message::Close(None)).await;
    ControlFlow::Break(ConnectionEnd::Stopped)
}

async fn send_packet(
    sink: &mut BridgeSink<'_>,
    packet: &BridgeClientMessage,
) -> ControlFlow<ConnectionEnd> {
    match serde_json::to_string(packet) {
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
