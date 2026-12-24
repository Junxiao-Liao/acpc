use std::sync::Arc;

use acpc_protocol::remote_work::{BridgeClientMessage, BridgeServerMessage};
use axum::extract::State;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::http::HeaderMap;
use axum::response::Response;
use futures_util::{SinkExt, StreamExt};
use tokio::sync::mpsc;
use uuid::Uuid;

use crate::ApiError;
use crate::hosted_auth::{self, HostedAuth};
use crate::remote_works::history::BridgeEventRejection;
use crate::remote_works::store::{BridgedRegistration, BridgedState};

pub(super) async fn connect_bridge(
    State(auth): State<HostedAuth>,
    headers: HeaderMap,
    upgrade: WebSocketUpgrade,
) -> Result<Response, ApiError> {
    let owner = hosted_auth::authenticated_email(&auth, &headers).await?;
    Ok(upgrade
        .max_message_size(512 * 1024)
        .max_frame_size(512 * 1024)
        .on_upgrade(move |socket| run_bridge_socket(auth, owner, socket)))
}

async fn run_bridge_socket(auth: HostedAuth, owner: String, socket: WebSocket) {
    let (mut sink, mut stream) = socket.split();
    let Some(Ok(Message::Text(first))) = stream.next().await else {
        return;
    };
    let Ok(BridgeClientMessage::Register {
        id,
        title,
        harness,
        cwd,
        controls,
        capabilities,
    }) = serde_json::from_str::<BridgeClientMessage>(&first)
    else {
        return;
    };
    let (out_tx, mut out_rx) = mpsc::channel::<BridgeServerMessage>(32);
    let Ok(state) = auth
        .remote_works
        .register_bridged(BridgedRegistration {
            owner: owner.clone(),
            id,
            title,
            harness,
            cwd,
            controls,
            capabilities,
            outbound: out_tx,
        })
        .await
    else {
        return;
    };
    let mut client_closed = false;
    loop {
        tokio::select! {
            Some(outbound) = out_rx.recv() => {
                let is_close = matches!(outbound, BridgeServerMessage::Close);
                if let Ok(encoded) = serde_json::to_string(&outbound)
                    && sink.send(Message::Text(encoded.into())).await.is_err()
                {
                    break;
                }
                if is_close {
                    break;
                }
            }
            incoming = stream.next() => {
                match incoming {
                    Some(Ok(Message::Text(text))) => {
                        match serde_json::from_str::<BridgeClientMessage>(&text) {
                            Ok(message) => {
                                if !handle_bridge_message(&auth, &owner, id, &state, message).await {
                                    break;
                                }
                            }
                            _ => {}
                        }
                    }
                    Some(Ok(Message::Ping(data))) => {
                        if sink.send(Message::Pong(data)).await.is_err() {
                            break;
                        }
                    }
                    Some(Ok(Message::Close(_))) => {
                        client_closed = true;
                        break;
                    }
                    Some(Err(_)) | None => break,
                    _ => {}
                }
            }
        }
    }
    if client_closed {
        auth.remote_works
            .unregister_bridged(&owner, id, &state)
            .await;
    } else {
        auth.remote_works
            .disconnect_bridged(&owner, id, &state)
            .await;
    }
}

async fn handle_bridge_message(
    auth: &HostedAuth,
    owner: &str,
    id: Uuid,
    state: &Arc<BridgedState>,
    message: BridgeClientMessage,
) -> bool {
    match message {
        BridgeClientMessage::Event { event } => {
            match auth
                .remote_works
                .push_bridged_event(owner, id, state, event, auth.web_push.as_ref())
                .await
            {
                Ok(()) | Err(BridgeEventRejection::Duplicate) => true,
                Err(_) => false,
            }
        }
        BridgeClientMessage::Controls { controls } => {
            auth.remote_works
                .update_bridged_controls(owner, id, state, controls)
                .await
                .is_ok()
        }
        BridgeClientMessage::Response {
            request_id,
            ok,
            payload,
        } => {
            auth.remote_works
                .complete_bridged_response(owner, id, request_id, ok, payload)
                .await;
            true
        }
        _ => true,
    }
}
