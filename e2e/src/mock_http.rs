use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::body::Bytes;
use axum::extract::State;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::http::{HeaderMap, Method, StatusCode};
use axum::response::sse::{Event as SseEvent, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::any;
use futures_util::StreamExt;
use tokio::sync::{Notify, oneshot};

use crate::failure_details::show;
use crate::waiting::at_least_the_longest_wait;

#[derive(Debug, Clone)]
pub struct RecordedRequest {
    pub method: String,
    pub path: String,
    pub headers: HashMap<String, String>,
    pub body: Vec<u8>,
}

impl RecordedRequest {
    pub fn body_json(&self) -> Option<serde_json::Value> {
        serde_json::from_slice(&self.body).ok()
    }

    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .get(&name.to_ascii_lowercase())
            .map(String::as_str)
    }
}

#[derive(Clone)]
pub struct RequestLog {
    inner: Arc<Mutex<Vec<RecordedRequest>>>,
    notify: Arc<Notify>,
}

impl Default for RequestLog {
    fn default() -> Self {
        Self::new()
    }
}

impl RequestLog {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(Mutex::new(Vec::new())),
            notify: Arc::new(Notify::new()),
        }
    }

    pub fn push(&self, request: RecordedRequest) {
        show(
            &format!("mock server asked {} {}", request.method, request.path),
            &String::from_utf8_lossy(&request.body),
        );
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(request);
        self.notify.notify_waiters();
    }

    pub fn all(&self) -> Vec<RecordedRequest> {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    pub fn matching(&self, method: &str, path: &str) -> Vec<RecordedRequest> {
        self.all()
            .into_iter()
            .filter(|request| request.method == method && request.path == path)
            .collect()
    }

    pub async fn wait_for_count(
        &self,
        count: usize,
        timeout_secs: u64,
    ) -> anyhow::Result<Vec<RecordedRequest>> {
        let deadline = std::time::Instant::now() + at_least_the_longest_wait(timeout_secs);
        loop {
            let current = self.all();
            if current.len() >= count {
                return Ok(current);
            }
            let remaining = deadline.saturating_duration_since(std::time::Instant::now());
            if remaining.is_zero() {
                anyhow::bail!(
                    "timed out waiting for {count} requests (got {})",
                    current.len()
                );
            }
            if tokio::time::timeout(remaining, self.notify.notified())
                .await
                .is_err()
            {
                anyhow::bail!(
                    "timed out waiting for {count} requests (got {})",
                    self.all().len()
                );
            }
        }
    }
}

#[derive(Clone)]
enum Endpoint {
    Json {
        status: StatusCode,
        body: serde_json::Value,
    },
    Text {
        status: StatusCode,
        body: String,
    },
    Sse {
        events: Vec<(Option<String>, String)>,
        hold_open: bool,
    },
    WebSocketEcho,
    WebSocketScripted {
        messages: Vec<String>,
    },
    Status(StatusCode),
}

#[derive(Clone)]
struct MockState {
    routes: Arc<Mutex<HashMap<(Method, String), Endpoint>>>,
    log: RequestLog,
}

pub struct MockServer {
    pub url: String,
    pub log: RequestLog,
    state: MockState,
    shutdown: Option<oneshot::Sender<()>>,
    task: Option<tokio::task::JoinHandle<()>>,
}

impl MockServer {
    pub async fn start() -> anyhow::Result<Self> {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let port = listener.local_addr()?.port();
        let log = RequestLog::new();
        let state = MockState {
            routes: Arc::new(Mutex::new(HashMap::new())),
            log: log.clone(),
        };
        let router = Router::new()
            .route("/ws", any(mock_ws_upgrade))
            .fallback(any(mock_fallback))
            .with_state(state.clone());
        let (shutdown_tx, shutdown_rx) = oneshot::channel::<()>();
        let task = tokio::spawn(async move {
            let _ = axum::serve(listener, router)
                .with_graceful_shutdown(async move {
                    let _ = shutdown_rx.await;
                })
                .await;
        });
        Ok(Self {
            url: format!("http://127.0.0.1:{port}"),
            log,
            state,
            shutdown: Some(shutdown_tx),
            task: Some(task),
        })
    }

    pub fn on_json(&self, method: &str, path: &str, status: u16, body: serde_json::Value) {
        self.insert(
            method,
            path,
            Endpoint::Json {
                status: StatusCode::from_u16(status).unwrap_or(StatusCode::OK),
                body,
            },
        );
    }

    pub fn on_text(&self, method: &str, path: &str, status: u16, body: &str) {
        self.insert(
            method,
            path,
            Endpoint::Text {
                status: StatusCode::from_u16(status).unwrap_or(StatusCode::OK),
                body: body.into(),
            },
        );
    }

    pub fn on_status(&self, method: &str, path: &str, status: u16) {
        self.insert(
            method,
            path,
            Endpoint::Status(StatusCode::from_u16(status).unwrap_or(StatusCode::OK)),
        );
    }

    pub fn on_sse(&self, path: &str, events: &[(Option<String>, String)], hold_open: bool) {
        self.on_sse_request("GET", path, events, hold_open);
    }

    pub fn on_sse_request(
        &self,
        method: &str,
        path: &str,
        events: &[(Option<String>, String)],
        hold_open: bool,
    ) {
        self.insert(
            method,
            path,
            Endpoint::Sse {
                events: events.to_vec(),
                hold_open,
            },
        );
    }

    pub fn on_ws_echo(&self) {
        self.insert("GET", "/ws", Endpoint::WebSocketEcho);
    }

    pub fn on_ws_scripted(&self, messages: &[String]) {
        self.insert(
            "GET",
            "/ws",
            Endpoint::WebSocketScripted {
                messages: messages.to_vec(),
            },
        );
    }

    fn insert(&self, method: &str, path: &str, endpoint: Endpoint) {
        let parsed = match method.to_ascii_uppercase().as_str() {
            "GET" => Method::GET,
            "POST" => Method::POST,
            "PUT" => Method::PUT,
            "DELETE" => Method::DELETE,
            "PATCH" => Method::PATCH,
            _ => Method::POST,
        };
        self.state
            .routes
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert((parsed, path.into()), endpoint);
    }

    pub async fn shutdown(mut self) {
        if let Some(shutdown) = self.shutdown.take() {
            let _ = shutdown.send(());
        }
        if let Some(task) = self.task.take() {
            let _ = tokio::time::timeout(std::time::Duration::from_secs(2), task).await;
        }
    }
}

impl Drop for MockServer {
    fn drop(&mut self) {
        if let Some(shutdown) = self.shutdown.take() {
            let _ = shutdown.send(());
        }
    }
}

async fn mock_ws_upgrade(
    State(state): State<MockState>,
    headers: HeaderMap,
    ws: WebSocketUpgrade,
) -> Response {
    record_headers_only(&state, &headers);
    let endpoint = state
        .routes
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .get(&(Method::GET, "/ws".into()))
        .cloned();
    match endpoint {
        Some(Endpoint::WebSocketEcho) => ws.on_upgrade(handle_ws_echo),
        Some(Endpoint::WebSocketScripted { messages }) => {
            ws.on_upgrade(move |socket| handle_ws_scripted(socket, messages))
        }
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}

fn record_headers_only(state: &MockState, headers: &HeaderMap) {
    let mut recorded = HashMap::new();
    for (name, value) in headers {
        recorded.insert(
            name.as_str().to_owned(),
            value.to_str().unwrap_or("").to_owned(),
        );
    }
    state.log.push(RecordedRequest {
        method: "GET".into(),
        path: "/ws".into(),
        headers: recorded,
        body: Vec::new(),
    });
}

async fn handle_ws_echo(mut socket: WebSocket) {
    while let Some(Ok(message)) = socket.recv().await {
        match message {
            Message::Text(_) | Message::Binary(_) => {
                if socket.send(message).await.is_err() {
                    return;
                }
            }
            Message::Ping(payload) => {
                if socket.send(Message::Pong(payload)).await.is_err() {
                    return;
                }
            }
            Message::Close(_) => return,
            Message::Pong(_) => {}
        }
    }
}

async fn handle_ws_scripted(mut socket: WebSocket, messages: Vec<String>) {
    for message in messages {
        if socket.send(Message::Text(message.into())).await.is_err() {
            return;
        }
    }
    while let Some(Ok(Message::Close(_) | Message::Text(_) | Message::Binary(_))) =
        socket.recv().await
    {}
}

async fn mock_fallback(
    State(state): State<MockState>,
    method: Method,
    uri: axum::http::Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let path = uri.path().to_owned();
    let mut recorded = HashMap::new();
    for (name, value) in &headers {
        recorded.insert(
            name.as_str().to_owned(),
            value.to_str().unwrap_or("").to_owned(),
        );
    }
    state.log.push(RecordedRequest {
        method: method.as_str().to_owned(),
        path: path.clone(),
        headers: recorded,
        body: body.to_vec(),
    });
    let endpoint = state
        .routes
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .get(&(method, path))
        .cloned();
    match endpoint {
        Some(Endpoint::Json { status, body }) => (status, axum::Json(body)).into_response(),
        Some(Endpoint::Text { status, body }) => (status, body).into_response(),
        Some(Endpoint::Status(status)) => status.into_response(),
        Some(Endpoint::Sse { events, hold_open }) => sse_response(events, hold_open),
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}

fn sse_response(events: Vec<(Option<String>, String)>, hold_open: bool) -> Response {
    let prepared: Vec<Result<SseEvent, std::convert::Infallible>> = events
        .into_iter()
        .map(|(kind, data)| {
            let mut event = SseEvent::default().data(data);
            if let Some(kind) = kind {
                event = event.event(kind);
            }
            Ok(event)
        })
        .collect();
    let stream = futures_util::stream::iter(prepared);
    if hold_open {
        let tail = futures_util::stream::pending();
        Sse::new(stream.chain(tail)).into_response()
    } else {
        Sse::new(stream).into_response()
    }
}
