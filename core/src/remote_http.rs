use std::sync::Arc;
use std::time::Duration;

use agent_client_protocol::{
    Channel, Client, ConnectTo, ConnectionDriver, RawJsonRpcMessage, TransportFrame,
};
use agent_client_protocol_http::HttpClient;
use anyhow::{anyhow, ensure};
use futures_util::StreamExt;
use reqwest::cookie::Jar;
use reqwest::header::{AUTHORIZATION, HeaderMap};
use serde_json::Value;
use tokio::sync::mpsc;
use tokio::time::timeout;

use crate::remote_endpoint::authorization;
use crate::transport::{CHANNEL_CAPACITY, MAX_FRAME_BYTES, WireTransport};

enum HttpEvent {
    ConsumerClosed,
    IncomingFrame(TransportFrame),
    IncomingClosed,
    DriverFinished,
    DriverFailed,
    Outgoing(Value),
    OutgoingClosed,
}

pub(crate) fn connect_http(
    endpoint: reqwest::Url,
    token: Option<&str>,
    cookies: Arc<Jar>,
) -> anyhow::Result<WireTransport> {
    let mut headers = HeaderMap::new();
    if let Some(header) = authorization(token)? {
        headers.insert(AUTHORIZATION, header);
    }
    let client = HttpClient::builder_with_endpoint(endpoint.as_str())
        .configure_http(|builder| {
            builder
                .default_headers(headers)
                .cookie_provider(cookies)
                .no_proxy()
                .redirect(reqwest::redirect::Policy::none())
                .connect_timeout(Duration::from_secs(10))
                .read_timeout(Duration::from_secs(120))
                .http2_keep_alive_interval(Duration::from_secs(30))
                .http2_keep_alive_timeout(Duration::from_secs(10))
                .http2_keep_alive_while_idle(true)
        })
        .build()
        .map_err(|_| anyhow!("cannot configure ACP HTTP transport"))?;
    let (channel, driver) = ConnectTo::<Client>::into_channel_and_future(client);
    let driver = driver.ok_or_else(|| anyhow!("ACP HTTP transport driver unavailable"))?;
    let (outgoing, from_peer) = mpsc::channel(CHANNEL_CAPACITY);
    let (to_peer, incoming) = mpsc::channel(CHANNEL_CAPACITY);
    let shutdown = tokio::spawn(drive_http(channel, driver, from_peer, to_peer));
    Ok(WireTransport {
        outgoing,
        incoming,
        shutdown,
        remote: None,
    })
}

async fn drive_http(
    channel: Channel,
    mut driver: ConnectionDriver,
    mut from_peer: mpsc::Receiver<Value>,
    to_peer: mpsc::Sender<anyhow::Result<Value>>,
) {
    let (mut sdk_incoming, sdk_outgoing) = channel.into_parts();
    let mut sdk_outgoing = Some(sdk_outgoing);
    loop {
        let event = tokio::select! {
            biased;
            _ = to_peer.closed() => HttpEvent::ConsumerClosed,
            frame = sdk_incoming.next() => match frame {
                Some(frame) => HttpEvent::IncomingFrame(frame),
                None => HttpEvent::IncomingClosed,
            },
            result = &mut driver => {
                if result.is_err() {
                    HttpEvent::DriverFailed
                } else {
                    HttpEvent::DriverFinished
                }
            },
            value = from_peer.recv() => match value {
                Some(value) => HttpEvent::Outgoing(value),
                None => HttpEvent::OutgoingClosed,
            },
        };
        match event {
            HttpEvent::ConsumerClosed | HttpEvent::OutgoingClosed => {
                if let Some(sdk_outgoing) = sdk_outgoing.take() {
                    close_http(sdk_outgoing, &mut driver).await;
                }
                return;
            }
            HttpEvent::IncomingClosed | HttpEvent::DriverFinished => return,
            HttpEvent::DriverFailed => {
                let _ = to_peer.try_send(Err(anyhow!("ACP remote transport failed")));
                return;
            }
            HttpEvent::IncomingFrame(frame) => {
                if !forward_http_frame(frame, &to_peer) {
                    return;
                }
            }
            HttpEvent::Outgoing(value) => {
                let raw = match outgoing_frame(value) {
                    Ok(raw) => raw,
                    Err(error) => {
                        let _ = to_peer.try_send(Err(error));
                        return;
                    }
                };
                let Some(sdk_outgoing) = sdk_outgoing.as_ref() else {
                    return;
                };
                if sdk_outgoing
                    .unbounded_send(TransportFrame::Single(raw))
                    .is_err()
                {
                    return;
                }
            }
        }
    }
}

async fn close_http<T>(sdk_outgoing: T, driver: &mut ConnectionDriver) {
    drop(sdk_outgoing);
    let _ = driver.request_finish();
    let _ = timeout(Duration::from_secs(2), driver).await;
}

fn forward_http_frame(
    frame: TransportFrame,
    to_peer: &mpsc::Sender<anyhow::Result<Value>>,
) -> bool {
    match frame {
        TransportFrame::Single(message) => {
            let Ok(bytes) = serde_json::to_string(&message) else {
                let _ = to_peer.try_send(Err(anyhow!("invalid ACP remote frame")));
                return false;
            };
            if bytes.len() > MAX_FRAME_BYTES {
                let _ = to_peer.try_send(Err(anyhow!("ACP remote frame exceeds the frame limit")));
                return false;
            }
            let Ok(value) = serde_json::from_str::<Value>(&bytes) else {
                let _ = to_peer.try_send(Err(anyhow!("invalid ACP remote frame")));
                return false;
            };
            to_peer.try_send(Ok(value)).is_ok()
        }
        _ => {
            let _ = to_peer.try_send(Err(anyhow!("invalid ACP remote frame")));
            false
        }
    }
}

fn outgoing_frame(value: Value) -> anyhow::Result<RawJsonRpcMessage> {
    let bytes =
        serde_json::to_string(&value).map_err(|_| anyhow!("invalid outgoing ACP message"))?;
    ensure!(
        bytes.len() <= MAX_FRAME_BYTES,
        "outgoing ACP message exceeds the frame limit"
    );
    serde_json::from_value(value).map_err(|_| anyhow!("invalid outgoing ACP message"))
}
