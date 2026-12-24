use std::sync::Arc;
use std::time::Duration;

use acpc_core::LocalEventStore;
use acpc_protocol::capabilities::SessionControls;
use acpc_protocol::events::{Event, SessionEvent};
use acpc_protocol::remote_work::{BridgeClientMessage, BridgeServerMessage};
use anyhow::anyhow;
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};

pub(crate) use super::workspace_index::workspace_files_payload;
use tokio::sync::mpsc;
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::remote_host::validate_origin;
use crate::strings::bridge;
use rust_i18n::t;

#[derive(Clone)]
pub(crate) struct BridgeRegistration {
    pub host_origin: String,
    pub bearer_token: String,
    pub logical_session_id: Uuid,
    pub title: String,
    pub harness: String,
    pub cwd: String,
    pub controls: SessionControls,
}

pub(crate) struct BridgeCommand {
    pub message: BridgeServerMessage,
    pub reply: mpsc::Sender<BridgeClientMessage>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum BridgeStatus {
    Connected,
    Reconnecting,
    AuthFailed,
}

pub(crate) struct LiveBridge {
    pub commands: mpsc::Receiver<BridgeCommand>,
    pub cancel: CancellationToken,
    pub status: tokio::sync::watch::Receiver<BridgeStatus>,
}

type WsStream =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

fn connect_request(
    host_origin: &str,
    bearer_token: &str,
) -> anyhow::Result<impl IntoClientRequest> {
    let origin = validate_origin(host_origin)?;
    let ws_url = if let Some(rest) = origin.strip_prefix("https://") {
        format!("wss://{rest}/api/remote-works/connect")
    } else if let Some(rest) = origin.strip_prefix("http://") {
        format!("ws://{rest}/api/remote-works/connect")
    } else {
        return Err(anyhow!(t!(bridge::UNSUPPORTED_SCHEME).to_string()));
    };
    let mut request = ws_url.into_client_request()?;
    let bearer = format!("Bearer {}", bearer_token.trim());
    request.headers_mut().insert(
        "Authorization",
        HeaderValue::from_str(&bearer)
            .map_err(|_| anyhow!(t!(bridge::INVALID_TOKEN_HEADER).to_string()))?,
    );
    Ok(request)
}

fn is_auth_failure(error: &tokio_tungstenite::tungstenite::Error) -> bool {
    use tokio_tungstenite::tungstenite::Error;
    match error {
        Error::Http(response) => {
            let status = response.status().as_u16();
            status == 401 || status == 403
        }
        _ => false,
    }
}

async fn register_stream(
    stream: &mut WsStream,
    registration: &BridgeRegistration,
) -> anyhow::Result<()> {
    use futures_util::SinkExt;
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

pub(crate) async fn start_bridge(
    registration: BridgeRegistration,
    store: LocalEventStore,
) -> anyhow::Result<LiveBridge> {
    let request = connect_request(&registration.host_origin, &registration.bearer_token)?;
    let (mut stream, _) = connect_async(request).await?;
    register_stream(&mut stream, &registration).await?;
    let (cmd_tx, cmd_rx) = mpsc::channel(32);
    let (out_tx, mut out_rx) = mpsc::channel::<BridgeClientMessage>(64);
    let (status_tx, status_rx) = tokio::sync::watch::channel(BridgeStatus::Connected);
    let cancel = CancellationToken::new();
    let task_cancel = cancel.clone();
    let task_registration = Arc::new(tokio::sync::RwLock::new(BridgeRegistration {
        controls: registration.controls.clone(),
        title: registration.title.clone(),
        harness: registration.harness.clone(),
        cwd: registration.cwd.clone(),
        host_origin: registration.host_origin.clone(),
        bearer_token: registration.bearer_token.clone(),
        logical_session_id: registration.logical_session_id,
    }));
    let session_id = registration.logical_session_id;
    let task_host_origin = registration.host_origin.clone();
    let task_bearer_token = registration.bearer_token.clone();
    tokio::spawn(async move {
        let mut stream = stream;
        let mut retry_attempt = 0_u32;
        'outer: loop {
            let connected = serve_connection(
                &mut stream,
                &store,
                session_id,
                &cmd_tx,
                &out_tx,
                &mut out_rx,
                &task_cancel,
                &task_registration,
            )
            .await;
            let _ = status_tx.send(BridgeStatus::Reconnecting);
            if task_cancel.is_cancelled() {
                break;
            }
            if connected {
                loop {
                    let retry = tokio::select! {
                        _ = task_cancel.cancelled() => break 'outer,
                        _ = tokio::time::sleep(reconnect_delay(retry_attempt)) => connect_async(
                            match connect_request(&task_host_origin, &task_bearer_token) {
                                Ok(request) => request,
                                Err(_) => break 'outer,
                            }
                        ).await,
                    };
                    match retry {
                        Ok((mut fresh, _)) => {
                            let registration = task_registration.read().await.clone();
                            if register_stream(&mut fresh, &registration)
                                .await
                                .is_ok()
                            {
                                stream = fresh;
                                retry_attempt = 0;
                                let _ = status_tx.send(BridgeStatus::Connected);
                                continue 'outer;
                            }
                        }
                        Err(error) if is_auth_failure(&error) => {
                            let _ = status_tx.send(BridgeStatus::AuthFailed);
                            break 'outer;
                        }
                        Err(_) => {}
                    }
                    retry_attempt = retry_attempt.saturating_add(1);
                }
            }
            break;
        }
    });
    Ok(LiveBridge {
        commands: cmd_rx,
        cancel,
        status: status_rx,
    })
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
            registration.title =
                t!(bridge::WORK_TITLE, harness = harness_id.as_str()).into_owned();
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

async fn serve_connection(
    stream: &mut WsStream,
    store: &LocalEventStore,
    session_id: Uuid,
    cmd_tx: &mpsc::Sender<BridgeCommand>,
    out_tx: &mpsc::Sender<BridgeClientMessage>,
    out_rx: &mut mpsc::Receiver<BridgeClientMessage>,
    task_cancel: &CancellationToken,
    registration: &Arc<tokio::sync::RwLock<BridgeRegistration>>,
) -> bool {
    let (mut sink, mut source) = stream.split();
    let mut subscription: Option<acpc_core::EventSubscription> = None;
    let mut heartbeat = tokio::time::interval(Duration::from_secs(20));
    heartbeat.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            _ = task_cancel.cancelled() => {
                let _ = send_bounded(&mut sink, Message::Close(None)).await;
                return false;
            }
            Some(message) = out_rx.recv() => {
                if let BridgeClientMessage::Controls { controls } = &message {
                    registration.write().await.controls = controls.clone();
                }
                let sent = match serde_json::to_string(&message) {
                    Ok(text) => send_bounded(&mut sink, Message::Text(text.into())).await,
                    Err(_) => false,
                };
                if !sent {
                    return true;
                }
            }
            batch = async {
                if let Some(subscription) = subscription.as_mut() {
                    subscription.next_batch().await
                } else {
                    std::future::pending::<anyhow::Result<Arc<[SessionEvent]>>>().await
                }
            } => {
                let Ok(batch) = batch else {
                    return true;
                };
                {
                    let mut registration = registration.write().await;
                    for event in batch.iter() {
                        apply_registration_event(&mut registration, event);
                    }
                }
                let mut sent = true;
                for event in batch.iter() {
                    let packet = BridgeClientMessage::Event { event: event.clone() };
                    sent = match serde_json::to_string(&packet) {
                        Ok(text) => send_bounded(&mut sink, Message::Text(text.into())).await,
                        Err(_) => false,
                    };
                    if !sent {
                        break;
                    }
                }
                if !sent {
                    return true;
                }
            }
            _ = heartbeat.tick() => {
                let sent = match serde_json::to_string(&BridgeClientMessage::Heartbeat) {
                    Ok(text) => send_bounded(&mut sink, Message::Text(text.into())).await,
                    Err(_) => false,
                };
                if !sent {
                    return true;
                }
            }
            incoming = source.next() => {
                match incoming {
                    Some(Ok(Message::Text(text))) => {
                        if let Ok(message) = serde_json::from_str::<BridgeServerMessage>(&text) {
                            match message {
                                BridgeServerMessage::Close => return false,
                                BridgeServerMessage::Registered { resume_seq, .. } => {
                                    match store.subscribe(session_id, resume_seq).await {
                                        Ok(fresh) => {
                                            subscription = Some(fresh);
                                        }
                                        Err(_) => {
                                            let _ = send_bounded(&mut sink, Message::Close(None)).await;
                                            return false;
                                        }
                                    }
                                }
                                message => {
                                    let command = BridgeCommand {
                                        message,
                                        reply: out_tx.clone(),
                                    };
                                    match cmd_tx.try_send(command) {
                                        Ok(()) => {}
                                        Err(mpsc::error::TrySendError::Full(command)) => {
                                            if let Some(request_id) = bridge_request_id(&command.message) {
                                                let _ = out_tx.try_send(BridgeClientMessage::Response {
                                                    request_id,
                                                    ok: false,
                                                    payload: error_payload(&t!(
                                                        bridge::ERROR_COMMAND_QUEUE_FULL
                                                    )),
                                                });
                                            }
                                        }
                                        Err(mpsc::error::TrySendError::Closed(_)) => return false,
                                    }
                                }
                            }
                        }
                    }
                    Some(Ok(Message::Ping(payload))) => {
                        if !send_bounded(&mut sink, Message::Pong(payload)).await {
                            return true;
                        }
                    }
                    Some(Ok(Message::Close(_))) | Some(Err(_)) | None => return true,
                    _ => {}
                }
            }
        }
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

pub(crate) async fn reply_bridge(
    reply: &mpsc::Sender<BridgeClientMessage>,
    request_id: Uuid,
    ok: bool,
    payload: Value,
) {
    let _ = reply
        .send(BridgeClientMessage::Response {
            request_id,
            ok,
            payload,
        })
        .await;
}

pub(crate) fn error_payload(message: &str) -> Value {
    json!({"error": message})
}

async fn send_bounded<S>(sink: &mut S, message: Message) -> bool
where
    S: futures_util::Sink<Message> + Unpin,
{
    tokio::time::timeout(Duration::from_secs(5), sink.send(message))
        .await
        .is_ok_and(|result| result.is_ok())
}
