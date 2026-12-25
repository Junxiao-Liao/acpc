use acpc_e2e::hosted_support::{HOSTNAME, HostedHost};
use acpc_protocol::remote_work::{BridgeClientMessage, BridgeServerMessage};
use anyhow::{Context, ensure};
use futures_util::{SinkExt, StreamExt, future::join_all};
use reqwest::{Response, StatusCode, header};
use std::time::Duration;
use tempfile::TempDir;
use tokio::net::TcpStream;
use tokio::time::{sleep, timeout};
use tokio_tungstenite::{
    MaybeTlsStream, WebSocketStream,
    tungstenite::{
        Error as WsError, Message, client::IntoClientRequest, protocol::frame::coding::CloseCode,
    },
};
use uuid::Uuid;

const STREAM: &str = "/api/live/changes";
const LIMIT: usize = 32;
const RELEASED: usize = 10;
const DEADLINE: Duration = Duration::from_secs(10);

async fn open(host: &HostedHost, token: Option<&str>) -> anyhow::Result<Response> {
    let request = host
        .client
        .get(host.url(STREAM))
        .header(header::ACCEPT, "text/event-stream");
    let request = match token {
        Some(token) => request.bearer_auth(token),
        None => request,
    };
    Ok(timeout(DEADLINE, request.send())
        .await
        .context("stream request exceeded deadline")??)
}

type HostedSocket = WebSocketStream<MaybeTlsStream<TcpStream>>;

async fn open_ws(
    host: &HostedHost,
    path: &str,
    token: &str,
) -> anyhow::Result<Result<HostedSocket, StatusCode>> {
    let mut request =
        format!("{}{path}", host.base.replacen("http://", "ws://", 1)).into_client_request()?;
    request
        .headers_mut()
        .insert(header::HOST, header::HeaderValue::from_static(HOSTNAME));
    request
        .headers_mut()
        .insert(header::AUTHORIZATION, format!("Bearer {token}").parse()?);
    match Box::pin(timeout(DEADLINE, tokio_tungstenite::connect_async(request)))
        .await
        .context("hosted websocket handshake timed out")?
    {
        Ok((socket, response)) => {
            assert_eq!(response.status(), StatusCode::SWITCHING_PROTOCOLS);
            Ok(Ok(socket))
        }
        Err(WsError::Http(response)) => Ok(Err(response.status())),
        Err(error) => Err(error.into()),
    }
}

async fn register_work(host: &HostedHost, token: &str) -> anyhow::Result<(Uuid, HostedSocket)> {
    let mut bridge = open_ws(host, "/api/remote-works/connect", token)
        .await?
        .map_err(|status| anyhow::anyhow!("bridge rejected with {status}"))?;
    let id = Uuid::new_v4();
    let request = BridgeClientMessage::Register {
        id,
        title: "stream-limit fixture".into(),
        harness: "fixture".into(),
        computer: None,
        cwd: "/workspace".into(),
        controls: Default::default(),
        capabilities: Vec::new(),
    };
    timeout(
        DEADLINE,
        bridge.send(Message::Text(serde_json::to_string(&request)?.into())),
    )
    .await??;
    let frame = timeout(DEADLINE, bridge.next())
        .await?
        .context("remote bridge closed before registration")??;
    let ack: BridgeServerMessage = serde_json::from_str(frame.to_text()?)?;
    assert!(matches!(ack,BridgeServerMessage::Registered{work_id,..} if work_id==id));
    Ok((id, bridge))
}

async fn check_stream(mut response: Response) -> anyhow::Result<Response> {
    assert_eq!(response.status(), StatusCode::OK);
    assert!(
        response
            .headers()
            .get(header::CONTENT_TYPE)
            .is_some_and(|v| v.as_bytes().starts_with(b"text/event-stream"))
    );
    timeout(DEADLINE, async {
        let mut first = Vec::new();
        while !first.windows(2).any(|pair| pair == b"\n\n") {
            first.extend_from_slice(
                &response
                    .chunk()
                    .await?
                    .context("stream ended before initial event")?,
            );
            ensure!(first.len() <= 4096, "oversized initial event");
        }
        let first = std::str::from_utf8(&first)?;
        assert!(
            first.lines().any(|line| line == "event: live_changed"),
            "{first:?}"
        );
        assert!(first.lines().any(|line| line == "data: {}"), "{first:?}");
        Ok::<_, anyhow::Error>(())
    })
    .await
    .context("missing initial SSE frame")??;
    Ok(response)
}

async fn assert_revoked_streams_close(
    mut stream: Response,
    mut socket: HostedSocket,
) -> anyhow::Result<()> {
    timeout(DEADLINE, async {
        tokio::try_join!(
            async {
                while stream.chunk().await?.is_some() {}
                Ok::<_, anyhow::Error>(())
            },
            async {
                loop {
                    match socket
                        .next()
                        .await
                        .context("websocket ended without normal close on logout")??
                    {
                        Message::Close(Some(frame)) => {
                            assert_eq!(frame.code, CloseCode::Normal);
                            break;
                        }
                        Message::Ping(_) => socket.flush().await?,
                        _ => {}
                    }
                }
                Ok::<_, anyhow::Error>(())
            }
        )?;
        Ok::<_, anyhow::Error>(())
    })
    .await
    .context("revoked session streams stayed open")??;
    Ok(())
}

#[tokio::test]
async fn hosted_stream_slots_recover_after_disconnected_clients() -> anyhow::Result<()> {
    const WEBSOCKETS: usize = 10;
    let root = TempDir::new()?;
    let (host, token) = HostedHost::start_and_login(root.path()).await?;
    assert_eq!(open(&host, None).await?.status(), StatusCode::UNAUTHORIZED);
    let (id, _bridge) = register_work(&host, &token).await?;
    let ws_path = format!("/api/works/{id}/ws");
    let (sse, ws) = tokio::join!(
        join_all((0..LIMIT - WEBSOCKETS).map(|_| open(&host, Some(&token)))),
        join_all((0..WEBSOCKETS).map(|_| open_ws(&host, &ws_path, &token))),
    );
    let mut active_http = Vec::new();
    for result in sse {
        active_http.push(check_stream(result?).await?);
    }
    let mut active_ws = Vec::new();
    for result in ws {
        active_ws.push(
            result?.map_err(|status| anyhow::anyhow!("reader websocket rejected with {status}"))?,
        );
    }
    let excess = join_all((0..2).map(|_| open(&host, Some(&token)))).await;
    for response in excess {
        let response = response?;
        assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
        assert!(
            timeout(DEADLINE, response.text())
                .await??
                .contains("hosted stream limit reached")
        );
    }
    assert!(matches!(
        open_ws(&host, &ws_path, &token).await?,
        Err(StatusCode::TOO_MANY_REQUESTS)
    ));
    active_http.truncate(active_http.len() - RELEASED / 2);
    active_ws.truncate(active_ws.len() - RELEASED / 2);
    timeout(DEADLINE, async {
        for _ in 0..RELEASED / 2 {
            loop {
                let replacement = open(&host, Some(&token)).await?;
                if replacement.status() == StatusCode::TOO_MANY_REQUESTS {
                    sleep(Duration::from_millis(25)).await;
                    continue;
                }
                active_http.push(check_stream(replacement).await?);
                break;
            }
            loop {
                match open_ws(&host, &ws_path, &token).await? {
                    Ok(socket) => {
                        active_ws.push(socket);
                        break;
                    }
                    Err(StatusCode::TOO_MANY_REQUESTS) => sleep(Duration::from_millis(25)).await,
                    Err(status) => {
                        anyhow::bail!("unexpected replacement websocket status: {status}")
                    }
                }
            }
        }
        Ok::<_, anyhow::Error>(())
    })
    .await
    .context("ten abrupt disconnects did not release ten hosted stream slots")??;
    assert_eq!(active_http.len() + active_ws.len(), LIMIT);
    assert_eq!(
        open(&host, Some(&token)).await?.status(),
        StatusCode::TOO_MANY_REQUESTS
    );
    assert_eq!(
        host.client
            .post(host.url("/api/auth/logout"))
            .bearer_auth(&token)
            .timeout(DEADLINE)
            .send()
            .await?
            .status(),
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        open(&host, Some(&token)).await?.status(),
        StatusCode::UNAUTHORIZED
    );
    assert!(matches!(
        open_ws(&host, &ws_path, &token).await?,
        Err(StatusCode::UNAUTHORIZED)
    ));
    let stream = active_http
        .pop()
        .context("SSE stream missing after logout")?;
    let socket = active_ws.pop().context("websocket missing after logout")?;
    assert_revoked_streams_close(stream, socket).await?;
    Ok(())
}
