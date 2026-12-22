use futures_util::{SinkExt, StreamExt};
use serde_json::Value;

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
        WsStream::connect(
            &self.base_url,
            &format!("/api/sessions/{session_id}/ws"),
            self.token.as_deref(),
        )
        .await
    }
}

pub struct SseEvent {
    pub event: Option<String>,
    pub data: String,
}

pub struct SseStream {
    response: reqwest::Response,
    buffer: String,
}

impl SseStream {
    pub async fn connect(base_url: &str, path: &str, token: Option<&str>) -> anyhow::Result<Self> {
        let url = format!("{}{}", base_url.trim_end_matches('/'), path);
        let client = reqwest::Client::new();
        let mut request = client.get(&url).header("accept", "text/event-stream");
        if let Some(token) = token {
            request = request.bearer_auth(token);
        }
        let response = request.send().await?;
        if !response.status().is_success() {
            anyhow::bail!("sse connect failed with status {}", response.status());
        }
        Ok(Self {
            response,
            buffer: String::new(),
        })
    }

    pub async fn next_event(&mut self, timeout_secs: u64) -> anyhow::Result<Option<SseEvent>> {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(timeout_secs);
        loop {
            if let Some(event) = self.parse_buffered() {
                return Ok(Some(event));
            }
            let remaining = deadline.saturating_duration_since(std::time::Instant::now());
            if remaining.is_zero() {
                return Ok(None);
            }
            let chunk = tokio::time::timeout(remaining, self.response.chunk()).await;
            match chunk {
                Ok(Ok(Some(bytes))) => {
                    self.buffer.push_str(&String::from_utf8_lossy(&bytes));
                }
                Ok(Ok(None)) => return Ok(None),
                Ok(Err(error)) => anyhow::bail!("sse read failed: {error}"),
                Err(_) => return Ok(None),
            }
        }
    }

    fn parse_buffered(&mut self) -> Option<SseEvent> {
        let position = self
            .buffer
            .find("\n\n")
            .or_else(|| self.buffer.find("\r\n\r\n"))?;
        let block = self.buffer[..position].to_owned();
        let consumed = if self.buffer[position..].starts_with("\r\n\r\n") {
            position + 4
        } else {
            position + 2
        };
        self.buffer = self.buffer[consumed..].to_owned();
        let mut event = None;
        let mut data = Vec::new();
        for line in block.lines() {
            if let Some(kind) = line.strip_prefix("event:") {
                event = Some(kind.trim().to_owned());
            } else if let Some(payload) = line.strip_prefix("data:") {
                data.push(payload.trim_start().to_owned());
            }
        }
        Some(SseEvent {
            event,
            data: data.join("\n"),
        })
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
        let mut request = tokio_tungstenite::tungstenite::http::Request::builder()
            .uri(&url)
            .body(())
            .map_err(|error| anyhow::anyhow!("ws request build failed: {error}"))?;
        if let Some(token) = token {
            request.headers_mut().insert(
                "authorization",
                format!("Bearer {token}")
                    .parse()
                    .map_err(|_| anyhow::anyhow!("invalid ws token"))?,
            );
        }
        let (stream, _) = tokio_tungstenite::connect_async(request).await?;
        Ok(Self { inner: stream })
    }

    pub async fn send_text(&mut self, text: &str) -> anyhow::Result<()> {
        self.inner
            .send(tokio_tungstenite::tungstenite::Message::Text(text.into()))
            .await?;
        Ok(())
    }

    pub async fn next_text(&mut self, timeout_secs: u64) -> anyhow::Result<Option<String>> {
        let result = tokio::time::timeout(
            std::time::Duration::from_secs(timeout_secs),
            self.inner.next(),
        )
        .await;
        match result {
            Ok(Some(Ok(tokio_tungstenite::tungstenite::Message::Text(text)))) => {
                Ok(Some(text.to_string()))
            }
            Ok(Some(Ok(tokio_tungstenite::tungstenite::Message::Binary(bytes)))) => {
                Ok(Some(String::from_utf8_lossy(&bytes).into_owned()))
            }
            Ok(Some(Ok(tokio_tungstenite::tungstenite::Message::Close(_)))) | Ok(None) => Ok(None),
            Ok(Some(Ok(_))) => Ok(Some(String::new())),
            Ok(Some(Err(error))) => anyhow::bail!("ws read failed: {error}"),
            Err(_) => anyhow::bail!("ws read timed out"),
        }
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
