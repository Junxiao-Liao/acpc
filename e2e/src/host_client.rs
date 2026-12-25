use std::net::SocketAddr;

use futures_util::{SinkExt, StreamExt};
use serde_json::Value;
use tokio_tungstenite::tungstenite::{
    Message, client::IntoClientRequest, protocol::frame::coding::CloseCode,
};
use uuid::Uuid;

use crate::{acpc_world::AcpcWorld, process::CliSession, resolve_acpc_host_bin};

pub async fn launch_host(
    world: &AcpcWorld,
    shutdown_on_eof: bool,
) -> anyhow::Result<(CliSession, HostClient, String)> {
    launch_host_with_env(world, shutdown_on_eof, &[]).await
}

pub async fn launch_host_with_env(
    world: &AcpcWorld,
    shutdown_on_eof: bool,
    env: &[(&str, String)],
) -> anyhow::Result<(CliSession, HostClient, String)> {
    let token = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
    let mut command = tokio::process::Command::new(resolve_acpc_host_bin());
    command
        .args(["--port", "0", "--data-dir"])
        .arg(&world.data_dir)
        .arg("--workspace-root")
        .arg(&world.workspace)
        .envs(env.iter().map(|(name, value)| (*name, value)));
    if shutdown_on_eof {
        command.arg("--shutdown-on-stdin-eof");
    }
    let mut host = CliSession::spawn_command(command)?;
    host.send_line(&token).await?;
    host.wait_stdout("\n", 1, 10).await?;
    let stdout = host.stdout_so_far();
    let listener = stdout
        .lines()
        .find_map(|line| line.strip_prefix("Listening: http://"))
        .ok_or_else(|| anyhow::anyhow!("host did not print readiness: {stdout}"))?;
    let addr: SocketAddr = listener.parse()?;
    assert!(addr.ip().is_loopback());
    assert_ne!(addr.port(), 0);
    Ok((
        host,
        HostClient::new(&format!("http://{addr}"))?.with_token(&token),
        token,
    ))
}
#[derive(Clone)]
pub struct HostClient {
    pub base_url: String,
    token: Option<String>,
    client: reqwest::Client,
}

#[derive(Debug)]
pub struct HostResponse {
    pub status: u16,
    pub body: Value,
    pub raw: String,
}

impl HostResponse {
    pub fn ok(&self) -> bool {
        (200..300).contains(&self.status)
    }
}

impl HostClient {
    pub fn new(base_url: &str) -> anyhow::Result<Self> {
        Ok(Self {
            base_url: base_url.trim_end_matches('/').to_owned(),
            token: None,
            client: reqwest::Client::builder()
                .timeout(std::time::Duration::from_secs(15))
                .build()?,
        })
    }

    pub fn with_token(mut self, token: &str) -> Self {
        self.token = Some(token.to_owned());
        self
    }

    fn request(&self, method: reqwest::Method, path: &str) -> reqwest::RequestBuilder {
        let url = format!("{}{}", self.base_url, path);
        let mut request = self.client.request(method, &url);
        if let Some(token) = self.token.as_deref() {
            request = request.bearer_auth(token);
        }
        request
    }

    async fn send(&self, request: reqwest::RequestBuilder) -> anyhow::Result<HostResponse> {
        let response = request.send().await?;
        let status = response.status().as_u16();
        let raw = response.text().await?;
        let body = serde_json::from_str(&raw).unwrap_or(Value::Null);
        Ok(HostResponse { status, body, raw })
    }

    pub async fn get(&self, path: &str) -> anyhow::Result<HostResponse> {
        self.send(self.request(reqwest::Method::GET, path)).await
    }

    pub async fn post_json(&self, path: &str, body: Value) -> anyhow::Result<HostResponse> {
        self.send(self.request(reqwest::Method::POST, path).json(&body))
            .await
    }

    pub async fn put_json(&self, path: &str, body: Value) -> anyhow::Result<HostResponse> {
        self.send(self.request(reqwest::Method::PUT, path).json(&body))
            .await
    }

    pub async fn delete(&self, path: &str) -> anyhow::Result<HostResponse> {
        self.send(self.request(reqwest::Method::DELETE, path)).await
    }

    pub async fn patch_json(&self, path: &str, body: Value) -> anyhow::Result<HostResponse> {
        self.send(self.request(reqwest::Method::PATCH, path).json(&body))
            .await
    }

    pub async fn create_session(&self, body: Value) -> anyhow::Result<HostResponse> {
        self.post_json("/api/sessions", body).await
    }

    pub async fn submit_prompt(
        &self,
        session_id: &str,
        text: &str,
    ) -> anyhow::Result<HostResponse> {
        self.post_json(
            &format!("/api/sessions/{session_id}/prompts"),
            serde_json::json!({"text": text}),
        )
        .await
    }

    pub async fn history(&self, session_id: &str) -> anyhow::Result<HostResponse> {
        self.get(&format!("/api/sessions/{session_id}/history"))
            .await
    }

    pub async fn events(
        &self,
        session_id: &str,
        after_seq: Option<i64>,
    ) -> anyhow::Result<HostResponse> {
        let path = match after_seq {
            Some(after) => format!("/api/sessions/{session_id}/events?after_seq={after}"),
            None => format!("/api/sessions/{session_id}/events"),
        };
        self.get(&path).await
    }

    pub async fn cancel_turn(
        &self,
        session_id: &str,
        turn_id: &str,
    ) -> anyhow::Result<HostResponse> {
        self.post_json(
            &format!("/api/sessions/{session_id}/turns/{turn_id}/cancel"),
            serde_json::json!({}),
        )
        .await
    }

    pub async fn stream_sse(&self, session_id: &str) -> anyhow::Result<SseStream> {
        SseStream::connect(
            &self.base_url,
            &format!("/api/sessions/{session_id}/stream"),
            self.token.as_deref(),
        )
        .await
    }

    pub async fn connect_ws(&self, session_id: &str) -> anyhow::Result<WsStream> {
        Box::pin(WsStream::connect(
            &self.base_url,
            &format!("/api/sessions/{session_id}/ws"),
            self.token.as_deref(),
        ))
        .await
    }

    pub async fn reconnect_sse(&self, session_id: &str, last_id: i64) -> anyhow::Result<SseStream> {
        SseStream::connect_from(
            &self.base_url,
            &format!("/api/sessions/{session_id}/stream"),
            self.token.as_deref(),
            Some(last_id),
        )
        .await
    }
}

pub struct SseEvent {
    pub id: Option<i64>,
    pub event: Option<String>,
    pub data: String,
}

pub struct SseStream {
    response: reqwest::Response,
    buffer: Vec<u8>,
}

impl SseStream {
    pub async fn connect(base_url: &str, path: &str, token: Option<&str>) -> anyhow::Result<Self> {
        Self::connect_from(base_url, path, token, None).await
    }

    pub async fn connect_from(
        base_url: &str,
        path: &str,
        token: Option<&str>,
        last_id: Option<i64>,
    ) -> anyhow::Result<Self> {
        let url = format!("{}{}", base_url.trim_end_matches('/'), path);
        let client = reqwest::Client::new();
        let mut request = client.get(&url).header("accept", "text/event-stream");
        if let Some(token) = token {
            request = request.bearer_auth(token);
        }
        if let Some(last_id) = last_id {
            request = request.header("last-event-id", last_id);
        }
        let response = request.send().await?;
        if !response.status().is_success() {
            anyhow::bail!("sse connect failed with status {}", response.status());
        }
        Ok(Self {
            response,
            buffer: Vec::new(),
        })
    }

    pub async fn next_event(&mut self, timeout_secs: u64) -> anyhow::Result<Option<SseEvent>> {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(timeout_secs);
        loop {
            if let Some(event) = self.parse_buffered()? {
                return Ok(Some(event));
            }
            let remaining = deadline.saturating_duration_since(std::time::Instant::now());
            if remaining.is_zero() {
                return Ok(None);
            }
            let chunk = tokio::time::timeout(remaining, self.response.chunk()).await;
            match chunk {
                Ok(Ok(Some(bytes))) => {
                    self.buffer.extend_from_slice(&bytes);
                }
                Ok(Ok(None)) => return Ok(None),
                Ok(Err(error)) => anyhow::bail!("sse read failed: {error}"),
                Err(_) => return Ok(None),
            }
        }
    }

    fn parse_buffered(&mut self) -> anyhow::Result<Option<SseEvent>> {
        loop {
            let delimiter = self
                .buffer
                .windows(2)
                .position(|part| part == b"\n\n")
                .map(|index| (index, 2));
            let crlf = self
                .buffer
                .windows(4)
                .position(|part| part == b"\r\n\r\n")
                .map(|index| (index, 4));
            let Some((position, len)) = delimiter.into_iter().chain(crlf).min() else {
                return Ok(None);
            };
            let block: Vec<_> = self.buffer.drain(..position + len).collect();
            let block = std::str::from_utf8(block.get(..position).unwrap_or(&[]))?;
            let mut id = None;
            let mut event = None;
            let mut data = Vec::new();
            for line in block.lines() {
                if let Some(value) = line.strip_prefix("id:") {
                    id = Some(value.trim().parse()?);
                }
                if let Some(kind) = line.strip_prefix("event:") {
                    event = Some(kind.trim().to_owned());
                }
                if let Some(payload) = line.strip_prefix("data:") {
                    data.push(payload.strip_prefix(' ').unwrap_or(payload));
                }
            }
            if !data.is_empty() {
                return Ok(Some(SseEvent {
                    id,
                    event,
                    data: data.join("\n"),
                }));
            }
        }
    }

    pub async fn wait_for_json(
        &mut self,
        needle: &str,
        timeout_secs: u64,
    ) -> anyhow::Result<Value> {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(timeout_secs);
        loop {
            let remaining = deadline.saturating_duration_since(std::time::Instant::now());
            if remaining.is_zero() {
                anyhow::bail!("timed out waiting for sse event containing {needle:?}");
            }
            if let Some(event) = self.next_event(remaining.as_secs().max(1)).await?
                && event.data.contains(needle)
            {
                return Ok(serde_json::from_str(&event.data).unwrap_or(Value::Null));
            }
        }
    }
}

pub struct WsStream {
    inner: tokio_tungstenite::WebSocketStream<
        tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
    >,
}

impl WsStream {
    pub async fn connect(base_url: &str, path: &str, token: Option<&str>) -> anyhow::Result<Self> {
        let ws_base = base_url
            .trim_end_matches('/')
            .replace("http://", "ws://")
            .replace("https://", "wss://");
        let url = format!("{ws_base}{path}");
        let mut request = url.into_client_request()?;
        if let Some(token) = token {
            request.headers_mut().insert(
                "authorization",
                format!("Bearer {token}")
                    .parse()
                    .map_err(|_| anyhow::anyhow!("invalid ws token"))?,
            );
        }
        let (stream, _) = Box::pin(tokio_tungstenite::connect_async(request)).await?;
        Ok(Self { inner: stream })
    }

    pub async fn send_text(&mut self, text: &str) -> anyhow::Result<()> {
        self.inner
            .send(tokio_tungstenite::tungstenite::Message::Text(text.into()))
            .await?;
        Ok(())
    }

    pub async fn next_message(&mut self, timeout_secs: u64) -> anyhow::Result<Option<Message>> {
        Ok(tokio::time::timeout(
            std::time::Duration::from_secs(timeout_secs),
            self.inner.next(),
        )
        .await?
        .transpose()?)
    }

    pub async fn next_text(&mut self, timeout_secs: u64) -> anyhow::Result<Option<String>> {
        match self.next_message(timeout_secs).await {
            Ok(Some(Message::Text(text))) => Ok(Some(text.to_string())),
            Ok(Some(Message::Binary(bytes))) => {
                Ok(Some(String::from_utf8_lossy(&bytes).into_owned()))
            }
            Ok(Some(Message::Close(_))) | Ok(None) => Ok(None),
            Ok(Some(_)) => Ok(Some(String::new())),
            Err(error) => anyhow::bail!("ws read failed: {error}"),
        }
    }

    pub async fn wait_close(&mut self, timeout_secs: u64) -> anyhow::Result<CloseCode> {
        tokio::time::timeout(std::time::Duration::from_secs(timeout_secs), async {
            loop {
                match self.next_message(timeout_secs).await? {
                    Some(Message::Close(Some(frame))) => return Ok(frame.code),
                    None | Some(Message::Close(None)) => {
                        anyhow::bail!("WebSocket closed without a close code")
                    }
                    Some(Message::Ping(_) | Message::Pong(_)) => {}
                    Some(frame) => {
                        anyhow::bail!("unexpected WebSocket frame before close: {frame:?}")
                    }
                }
            }
        })
        .await?
    }

    pub async fn wait_for_json(
        &mut self,
        needle: &str,
        timeout_secs: u64,
    ) -> anyhow::Result<Value> {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(timeout_secs);
        loop {
            if deadline
                .saturating_duration_since(std::time::Instant::now())
                .is_zero()
            {
                anyhow::bail!("timed out waiting for ws message containing {needle:?}");
            }
            if let Some(text) = self.next_text(timeout_secs).await? {
                if text.contains(needle) {
                    return Ok(serde_json::from_str(&text).unwrap_or(Value::Null));
                }
            } else {
                anyhow::bail!("ws closed before {needle:?}");
            }
        }
    }
}
