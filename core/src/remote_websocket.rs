use std::sync::Arc;
use std::time::Duration;

use anyhow::anyhow;
use futures_util::{SinkExt, StreamExt};
use reqwest::cookie::{CookieStore, Jar};
use reqwest::header::{AUTHORIZATION, COOKIE, SET_COOKIE};
use serde_json::Value;
use tokio::net::TcpStream;
use tokio::sync::mpsc;
use tokio::time::{Instant, MissedTickBehavior, interval_at, timeout};
use tokio_tungstenite::connect_async_with_config;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};

use crate::remote_endpoint::authorization;
use crate::transport::{CHANNEL_CAPACITY, MAX_FRAME_BYTES, WireTransport};

type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;

enum SocketEvent {
    ConsumerClosed,
    Message(Message),
    SocketClosed,
    TransportFailure,
    Heartbeat,
    Outgoing(Value),
    OutgoingClosed,
}

pub(crate) async fn connect_websocket(
    endpoint: reqwest::Url,
    token: Option<&str>,
    cookies: Arc<Jar>,
) -> anyhow::Result<WireTransport> {
    let mut request = endpoint
        .as_str()
        .into_client_request()
        .map_err(|_| anyhow!("invalid ACP WebSocket request"))?;
    if let Some(header) = authorization(token)? {
        request.headers_mut().insert(AUTHORIZATION, header);
    }
    let mut cookie_url = endpoint.clone();
    cookie_url
        .set_scheme(if endpoint.scheme() == "wss" {
            "https"
        } else {
            "http"
        })
        .map_err(|_| anyhow!("invalid ACP WebSocket endpoint"))?;
    if let Some(mut header) = cookies.cookies(&cookie_url) {
        header.set_sensitive(true);
        request.headers_mut().insert(COOKIE, header);
    }
    let config = WebSocketConfig::default()
        .max_message_size(Some(MAX_FRAME_BYTES))
        .max_frame_size(Some(MAX_FRAME_BYTES));
    let (socket, response) = timeout(
        Duration::from_secs(10),
        connect_async_with_config(request, Some(config), false),
    )
    .await
    .map_err(|_| anyhow!("ACP WebSocket connection timed out"))?
    .map_err(|_| anyhow!("ACP WebSocket connection failed"))?;
    cookies.set_cookies(
        &mut response.headers().get_all(SET_COOKIE).iter(),
        &cookie_url,
    );
    let (outgoing, from_peer) = mpsc::channel(CHANNEL_CAPACITY);
    let (to_peer, incoming) = mpsc::channel(CHANNEL_CAPACITY);
    let shutdown = tokio::spawn(drive_websocket(socket, from_peer, to_peer));
    Ok(WireTransport {
        outgoing,
        incoming,
        shutdown,
        remote: None,
    })
}

async fn drive_websocket(
    mut socket: Socket,
    mut from_peer: mpsc::Receiver<Value>,
    to_peer: mpsc::Sender<anyhow::Result<Value>>,
) {
    let mut heartbeat = interval_at(
        Instant::now() + Duration::from_secs(20),
        Duration::from_secs(20),
    );
    heartbeat.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut ping_nonce = 0u64;
    let mut pending_ping = None::<u64>;
    loop {
        let event = tokio::select! {
            _ = to_peer.closed() => SocketEvent::ConsumerClosed,
            message = socket.next() => match message {
                Some(Ok(message)) => SocketEvent::Message(message),
                Some(Err(_)) => SocketEvent::TransportFailure,
                None => SocketEvent::SocketClosed,
            },
            _ = heartbeat.tick() => SocketEvent::Heartbeat,
            value = from_peer.recv() => match value {
                Some(value) => SocketEvent::Outgoing(value),
                None => SocketEvent::OutgoingClosed,
            },
        };
        match event {
            SocketEvent::ConsumerClosed | SocketEvent::OutgoingClosed => {
                close_socket(&mut socket).await;
                return;
            }
            SocketEvent::SocketClosed => return,
            SocketEvent::TransportFailure => {
                let _ = to_peer.try_send(Err(anyhow!("ACP WebSocket transport failed")));
                return;
            }
            SocketEvent::Message(Message::Text(text)) => {
                let text = text.as_str();
                if text.len() > MAX_FRAME_BYTES {
                    let _ = to_peer.try_send(Err(anyhow!("invalid ACP WebSocket frame")));
                    return;
                }
                let value = match serde_json::from_str::<Value>(text) {
                    Ok(value) => value,
                    Err(_) => {
                        let _ = to_peer.try_send(Err(anyhow!("invalid ACP WebSocket frame")));
                        return;
                    }
                };
                if to_peer.try_send(Ok(value)).is_err() {
                    return;
                }
            }
            SocketEvent::Message(Message::Binary(_) | Message::Frame(_)) => {}
            SocketEvent::Message(Message::Ping(_)) => {
                if !flush_socket(&mut socket, &to_peer).await {
                    return;
                }
            }
            SocketEvent::Message(Message::Pong(bytes)) => {
                if bytes.len() == 8 {
                    let mut nonce = [0; 8];
                    nonce.copy_from_slice(&bytes[..8]);
                    let nonce = u64::from_be_bytes(nonce);
                    if pending_ping == Some(nonce) {
                        pending_ping = None;
                    }
                }
            }
            SocketEvent::Message(Message::Close(_)) => return,
            SocketEvent::Heartbeat => {
                if pending_ping.is_some() {
                    let _ = to_peer.try_send(Err(anyhow!("ACP WebSocket heartbeat failed")));
                    return;
                }
                ping_nonce = ping_nonce.wrapping_add(1);
                let payload = ping_nonce.to_be_bytes().to_vec().into();
                if !send_socket(&mut socket, Message::Ping(payload), &to_peer).await {
                    return;
                }
                pending_ping = Some(ping_nonce);
            }
            SocketEvent::Outgoing(value) => {
                let bytes = match serde_json::to_string(&value) {
                    Ok(bytes) => bytes,
                    Err(_) => {
                        let _ = to_peer.try_send(Err(anyhow!("invalid outgoing ACP message")));
                        return;
                    }
                };
                if bytes.len() > MAX_FRAME_BYTES {
                    let _ = to_peer
                        .try_send(Err(anyhow!("outgoing ACP message exceeds the frame limit")));
                    return;
                }
                if !send_socket(&mut socket, Message::Text(bytes.into()), &to_peer).await {
                    return;
                }
            }
        }
    }
}

async fn send_socket(
    socket: &mut Socket,
    message: Message,
    to_peer: &mpsc::Sender<anyhow::Result<Value>>,
) -> bool {
    match timeout(Duration::from_secs(10), socket.send(message)).await {
        Ok(Ok(())) => true,
        _ => {
            let _ = to_peer.try_send(Err(anyhow!("ACP WebSocket transport failed")));
            false
        }
    }
}

async fn flush_socket(socket: &mut Socket, to_peer: &mpsc::Sender<anyhow::Result<Value>>) -> bool {
    match timeout(Duration::from_secs(10), socket.flush()).await {
        Ok(Ok(())) => true,
        _ => {
            let _ = to_peer.try_send(Err(anyhow!("ACP WebSocket transport failed")));
            false
        }
    }
}

async fn close_socket(socket: &mut Socket) {
    let _ = timeout(Duration::from_secs(2), socket.close(None)).await;
}
