use std::time::Duration;

use acpc_core::LocalEventStore;
use acpc_protocol::capabilities::SessionControls;
use acpc_protocol::remote_work::{BridgeClientMessage, BridgeServerMessage};
use anyhow::anyhow;
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::sync::mpsc;
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::remote_host::validate_origin;

pub struct BridgeRegistration {
    pub host_origin: String,
    pub bearer_token: String,
    pub logical_session_id: Uuid,
    pub title: String,
    pub harness: String,
    pub cwd: String,
    pub controls: SessionControls,
}

pub struct BridgeCommand {
    pub message: BridgeServerMessage,
    pub reply: mpsc::Sender<BridgeClientMessage>,
}

pub struct LiveBridge {
    pub commands: mpsc::Receiver<BridgeCommand>,
    pub cancel: CancellationToken,
}

pub async fn start_bridge(
    registration: BridgeRegistration,
    store: LocalEventStore,
) -> anyhow::Result<LiveBridge> {
    let origin = validate_origin(&registration.host_origin)?;
    let ws_url = if let Some(rest) = origin.strip_prefix("https://") {
        format!("wss://{rest}/api/remote-works/connect")
    } else if let Some(rest) = origin.strip_prefix("http://") {
        format!("ws://{rest}/api/remote-works/connect")
    } else {
        return Err(anyhow!("unsupported bridge host scheme"));
    };
    let mut request = ws_url.into_client_request()?;
    let bearer = format!("Bearer {}", registration.bearer_token.trim());
    request.headers_mut().insert(
        "Authorization",
        HeaderValue::from_str(&bearer).map_err(|_| anyhow!("invalid bridge token header"))?,
    );
    let (stream, _) = connect_async(request).await?;
    let (mut sink, mut source) = stream.split();
    let register = BridgeClientMessage::Register {
        id: registration.logical_session_id,
        title: registration.title,
        harness: registration.harness,
        cwd: registration.cwd,
        controls: registration.controls,
    };
    sink.send(Message::Text(serde_json::to_string(&register)?.into()))
        .await?;
    let (cmd_tx, cmd_rx) = mpsc::channel(32);
    let (out_tx, mut out_rx) = mpsc::channel::<BridgeClientMessage>(64);
    let cancel = CancellationToken::new();
    let task_cancel = cancel.clone();
    let session_id = registration.logical_session_id;
    tokio::spawn(async move {
        let mut cursor = 0i64;
        let mut poll = tokio::time::interval(Duration::from_millis(120));
        poll.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut heartbeat = tokio::time::interval(Duration::from_secs(20));
        heartbeat.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                _ = task_cancel.cancelled() => {
                    let _ = sink.send(Message::Close(None)).await;
                    break;
                }
                Some(message) = out_rx.recv() => {
                    if let Ok(text) = serde_json::to_string(&message)
                        && sink.send(Message::Text(text.into())).await.is_err()
                    {
                        break;
                    }
                }
                _ = poll.tick() => {
                    if let Ok(events) = store.replay(session_id, cursor).await {
                        for event in events {
                            cursor = cursor.max(event.seq);
                            let packet = BridgeClientMessage::Event { event };
                            if let Ok(text) = serde_json::to_string(&packet)
                                && sink.send(Message::Text(text.into())).await.is_err()
                            {
                                return;
                            }
                        }
                    }
                }
                _ = heartbeat.tick() => {
                    if let Ok(text) = serde_json::to_string(&BridgeClientMessage::Heartbeat)
                        && sink.send(Message::Text(text.into())).await.is_err()
                    {
                        break;
                    }
                }
                incoming = source.next() => {
                    match incoming {
                        Some(Ok(Message::Text(text))) => {
                            if let Ok(message) = serde_json::from_str::<BridgeServerMessage>(&text) {
                                if matches!(message, BridgeServerMessage::Close) {
                                    break;
                                }
                                if matches!(message, BridgeServerMessage::Registered { .. }) {
                                    continue;
                                }
                                let _ = cmd_tx.send(BridgeCommand {
                                    message,
                                    reply: out_tx.clone(),
                                }).await;
                            }
                        }
                        Some(Ok(Message::Ping(payload))) => {
                            if sink.send(Message::Pong(payload)).await.is_err() {
                                break;
                            }
                        }
                        Some(Ok(Message::Close(_))) | Some(Err(_)) | None => break,
                        _ => {}
                    }
                }
            }
        }
    });
    Ok(LiveBridge {
        commands: cmd_rx,
        cancel,
    })
}

pub async fn reply_bridge(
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

pub fn error_payload(message: &str) -> Value {
    json!({"error": message})
}
