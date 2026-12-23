use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::time::Duration;

use acpc_e2e::{process::CliSession, resolve_acpc_host_bin, target_binary};
use anyhow::{Context, ensure};
use reqwest::header::{CONTENT_TYPE, HOST, HeaderMap, HeaderValue};
use reqwest::{Client, Method, Response, StatusCode};
use serde_json::{Value, json};
use tokio::time::{Instant, timeout};
use uuid::Uuid;

use crate::hosted_support::{
    CAPPED_EMAIL, HOSTNAME, ORIGIN, RACE_EMAIL, SECOND_EMAIL, SMTP_PASSWORD, SMTP_USER, SmtpServer,
    extract_otp,
};

const STARTUP_TIMEOUT: Duration = Duration::from_secs(10);
const API_TIMEOUT: Duration = Duration::from_secs(10);

pub struct CloudFixture {
    pub smtp: SmtpServer,
    config: PathBuf,
    signing_key: String,
}

pub struct CloudHost {
    process: Option<CliSession>,
    pub base: String,
    pub client: Client,
    address: SocketAddr,
}

pub struct SseFrame {
    pub event: String,
    pub data: Value,
}

pub struct SseReader {
    response: Response,
    buffer: Vec<u8>,
}

impl CloudFixture {
    pub async fn open(root: &Path) -> anyhow::Result<Self> {
        make_private(root)?;
        let smtp = SmtpServer::start(root).await?;
        let config = write_auth_config(root, &smtp)?;
        Ok(Self {
            smtp,
            config,
            signing_key: new_signing_key(),
        })
    }

    pub async fn start(&self, runtime: &Path) -> anyhow::Result<CloudHost> {
        let mut command = tokio::process::Command::new(resolve_acpc_host_bin());
        command
            .arg("--auth-config")
            .arg(&self.config)
            .args(["--port", "0"])
            .arg("--secret-chat-runtime")
            .arg(runtime)
            .env("ACPC_E2E_SIGNING_KEY", &self.signing_key)
            .env("ACPC_E2E_SMTP_USER", SMTP_USER)
            .env("ACPC_E2E_SMTP_PASSWORD", SMTP_PASSWORD);
        let process = CliSession::spawn_command(command)?;
        process.wait_stdout("\n", 1, 10).await?;
        let stdout = process.stdout_so_far();
        let address: SocketAddr = stdout
            .lines()
            .find_map(|line| line.strip_prefix("Listening: http://"))
            .with_context(|| {
                format!(
                    "hosted server did not print readiness; stderr: {}",
                    process.stderr_so_far()
                )
            })?
            .parse()?;
        ensure!(
            address.ip().is_loopback() && address.port() != 0,
            "invalid loopback hosted listener"
        );
        CloudHost::new(process, address)
    }
}

impl CloudHost {
    fn new(process: CliSession, address: SocketAddr) -> anyhow::Result<Self> {
        Ok(Self {
            process: Some(process),
            base: format!("http://{address}"),
            client: pinned_client()?,
            address,
        })
    }

    pub fn url(&self, path: &str) -> String {
        format!("{}{path}", self.base)
    }

    pub fn address(&self) -> SocketAddr {
        self.address
    }

    pub async fn api_json(
        &self,
        method: Method,
        path: &str,
        token: &str,
        body: Option<&Value>,
    ) -> anyhow::Result<(StatusCode, Value)> {
        self.api_json_timeout(method, path, token, body, API_TIMEOUT)
            .await
    }

    pub async fn api_json_timeout(
        &self,
        method: Method,
        path: &str,
        token: &str,
        body: Option<&Value>,
        wait: Duration,
    ) -> anyhow::Result<(StatusCode, Value)> {
        let mut request = self
            .client
            .request(method, self.url(path))
            .bearer_auth(token)
            .timeout(wait);
        if let Some(body) = body {
            request = request.json(body);
        }
        let response = request.send().await?;
        let status = response.status();
        let text = response.text().await?;
        let value = serde_json::from_str(&text).unwrap_or(Value::String(text));
        Ok((status, value))
    }

    pub async fn open_sse(&self, path: &str, token: &str) -> anyhow::Result<SseReader> {
        let response = timeout(
            STARTUP_TIMEOUT,
            self.client.get(self.url(path)).bearer_auth(token).send(),
        )
        .await
        .context("SSE request timed out")??;
        ensure!(
            response.status() == StatusCode::OK,
            "SSE rejected with {}",
            response.status()
        );
        ensure!(
            response
                .headers()
                .get(CONTENT_TYPE)
                .and_then(|value| value.to_str().ok())
                .is_some_and(|value| value.starts_with("text/event-stream")),
            "SSE response is not text/event-stream"
        );
        Ok(SseReader {
            response,
            buffer: Vec::new(),
        })
    }

    pub async fn stop(mut self) -> anyhow::Result<()> {
        let address = self.address;
        drop(self.process.take());
        timeout(STARTUP_TIMEOUT, async {
            loop {
                match tokio::net::TcpStream::connect(address).await {
                    Ok(_) => tokio::time::sleep(Duration::from_millis(20)).await,
                    Err(_) => return,
                }
            }
        })
        .await
        .context("host listener did not close after stop")?;
        Ok(())
    }
}

impl Drop for CloudHost {
    fn drop(&mut self) {
        drop(self.process.take());
    }
}

impl SseReader {
    pub async fn expect_idle(&mut self, window: Duration) -> anyhow::Result<()> {
        ensure!(
            self.buffer.is_empty(),
            "stream has unconsumed buffered bytes"
        );
        match timeout(window, self.response.chunk()).await {
            Err(_) => Ok(()),
            Ok(Ok(None)) => anyhow::bail!("stream closed while expecting silence"),
            Ok(Ok(Some(chunk))) => anyhow::bail!("unexpected stream bytes: {chunk:?}"),
            Ok(Err(error)) => Err(error.into()),
        }
    }

    pub async fn next_event(&mut self, window: Duration) -> anyhow::Result<Option<SseFrame>> {
        let deadline = Instant::now() + window;
        loop {
            if let Some(end) = self.buffer.windows(2).position(|pair| pair == b"\n\n") {
                let block: Vec<u8> = self.buffer.drain(..end + 2).collect();
                if let Some(frame) = parse_sse_block(&block)? {
                    return Ok(Some(frame));
                }
                continue;
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            ensure!(!remaining.is_zero(), "timed out waiting for SSE event");
            let chunk = timeout(remaining, self.response.chunk())
                .await
                .context("timed out waiting for SSE bytes")??;
            match chunk {
                Some(bytes) => self.buffer.extend_from_slice(&bytes),
                None => return Ok(None),
            }
        }
    }
}

fn parse_sse_block(block: &[u8]) -> anyhow::Result<Option<SseFrame>> {
    let text = String::from_utf8_lossy(block);
    let mut event = None;
    let mut data = Vec::new();
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("event:") {
            event = Some(rest.trim().to_owned());
        } else if let Some(rest) = line.strip_prefix("data:") {
            data.push(rest.trim().to_owned());
        }
    }
    let Some(event) = event else {
        return Ok(None);
    };
    let joined = data.join("\n");
    let data = if joined.is_empty() {
        json!({})
    } else {
        serde_json::from_str(&joined)?
    };
    Ok(Some(SseFrame { event, data }))
}

pub async fn native_login(
    host: &CloudHost,
    smtp: &mut SmtpServer,
    email: &str,
) -> anyhow::Result<String> {
    let response = host
        .client
        .post(host.url("/api/auth/otp/request"))
        .json(&json!({"email":email}))
        .timeout(API_TIMEOUT)
        .send()
        .await?;
    let status = response.status();
    let body: Value = response.json().await?;
    ensure!(
        status == StatusCode::ACCEPTED && body == json!({"status":"accepted"}),
        "unexpected OTP request response: {status} {body}"
    );
    let delivery = smtp.next_delivery().await?;
    ensure!(
        delivery.recipient.as_deref() == Some(email),
        "unexpected SMTP recipient"
    );
    ensure!(
        delivery.authenticated.as_deref() == Some(SMTP_USER),
        "unexpected SMTP authentication"
    );
    let code = extract_otp(&delivery.data)?;
    let response = host
        .client
        .post(host.url("/api/auth/otp/verify"))
        .header("X-ACPC-Client", "native")
        .json(&json!({"email":email,"code":code}))
        .timeout(API_TIMEOUT)
        .send()
        .await?;
    let status = response.status();
    let body: Value = response.json().await?;
    ensure!(
        status == StatusCode::OK,
        "native verify rejected with {status}: {body}"
    );
    ensure!(body["email"] == json!(email), "unexpected verify identity");
    let token = body["token"]
        .as_str()
        .filter(|token| !token.is_empty())
        .context("missing native session token")?;
    Ok(token.to_owned())
}

pub fn write_runtime_fixture(
    directory: &Path,
    targets: bool,
    tiny: bool,
) -> anyhow::Result<PathBuf> {
    std::fs::create_dir_all(directory)?;
    let agent = target_binary("hosted_agent").display().to_string();
    let args = json!([directory.display().to_string()]);
    let mut config = json!({
        "podman":target_binary("mock_podman").display().to_string(),
        "image":digest(1),
        "command":agent,
        "args":args,
    });
    if targets {
        let mut alpha_models = json!({
            "alpha-fast":{"tokenizer":"cl100k_base","context_tokens":8192,"reserve_tokens":1024}
        });
        if tiny {
            alpha_models["tiny"] =
                json!({"tokenizer":"cl100k_base","context_tokens":900,"reserve_tokens":300});
        }
        config["default_target"] = json!("alpha");
        config["targets"] = json!({
            "alpha":{
                "image":digest(1),
                "command":agent,
                "args":args,
                "default_model":"alpha-fast",
                "models":alpha_models,
            },
            "beta":{
                "image":digest(2),
                "command":agent,
                "args":args,
                "default_model":"beta-deep",
                "models":{
                    "beta-deep":{"tokenizer":"o200k_base","context_tokens":8192,"reserve_tokens":1024}
                },
            }
        });
    }
    let path = directory.join("runtime.json");
    std::fs::write(&path, serde_json::to_vec(&config)?)?;
    Ok(path)
}

pub fn digest(byte: u8) -> String {
    format!("sha256:{}", format!("{byte:02x}").repeat(32))
}

pub fn read_jsonl(path: &Path) -> anyhow::Result<Vec<Value>> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error.into()),
    };
    let complete = match text.rfind('\n') {
        Some(end) if end + 1 < text.len() => &text[..end],
        Some(_) => &text[..],
        None => "",
    };
    complete
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| serde_json::from_str(line).map_err(Into::into))
        .collect()
}

pub fn read_text_or_empty(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_default()
}

pub async fn post_turn(
    host: &CloudHost,
    chat: &str,
    token: &str,
    text: &str,
    after_seq: i64,
    request_id: Option<Uuid>,
    wait: Duration,
) -> anyhow::Result<(StatusCode, Value)> {
    post_turn_endpoint(
        TurnTransport {
            client: &host.client,
            base: &host.base,
        },
        chat,
        token,
        text,
        after_seq,
        request_id,
        wait,
    )
    .await
}

pub fn spawn_post_turn(
    host: &CloudHost,
    chat: &str,
    token: &str,
    text: &str,
    after_seq: i64,
    request_id: Option<Uuid>,
    wait: Duration,
) -> tokio::task::JoinHandle<anyhow::Result<(StatusCode, Value)>> {
    let client = host.client.clone();
    let base = host.base.clone();
    let chat = chat.to_owned();
    let token = token.to_owned();
    let text = text.to_owned();
    tokio::spawn(async move {
        post_turn_endpoint(
            TurnTransport {
                client: &client,
                base: &base,
            },
            &chat,
            &token,
            &text,
            after_seq,
            request_id,
            wait,
        )
        .await
    })
}

struct TurnTransport<'a> {
    client: &'a Client,
    base: &'a str,
}

async fn post_turn_endpoint(
    transport: TurnTransport<'_>,
    chat: &str,
    token: &str,
    text: &str,
    after_seq: i64,
    request_id: Option<Uuid>,
    wait: Duration,
) -> anyhow::Result<(StatusCode, Value)> {
    let mut body = json!({"text":text,"after_seq":after_seq});
    if let Some(request_id) = request_id {
        body["request_id"] = json!(request_id);
    }
    let response = transport
        .client
        .post(format!("{}/api/cloud/chats/{chat}/prompts", transport.base))
        .bearer_auth(token)
        .json(&body)
        .timeout(wait)
        .send()
        .await?;
    let status = response.status();
    let text = response.text().await?;
    let value = serde_json::from_str(&text).unwrap_or(Value::String(text));
    Ok((status, value))
}

pub async fn events(
    host: &CloudHost,
    chat: &str,
    token: &str,
    after_seq: i64,
) -> anyhow::Result<Vec<Value>> {
    let (status, body) = host
        .api_json(
            Method::GET,
            &format!("/api/cloud/chats/{chat}/events?after_seq={after_seq}"),
            token,
            None,
        )
        .await?;
    ensure!(status == StatusCode::OK, "events rejected: {status} {body}");
    body.as_array()
        .cloned()
        .context("events response was not an array")
}

pub async fn current_head(host: &CloudHost, chat: &str, token: &str) -> anyhow::Result<i64> {
    let (status, body) = host
        .api_json(
            Method::GET,
            &format!("/api/cloud/chats/{chat}/history"),
            token,
            None,
        )
        .await?;
    ensure!(
        status == StatusCode::OK,
        "history rejected: {status} {body}"
    );
    body["head"].as_i64().context("history head missing")
}

pub fn answer_text(turn: &Value) -> anyhow::Result<String> {
    let events = turn.as_array().context("turn was not an array")?;
    let answers: Vec<Option<&str>> = events
        .iter()
        .filter(|event| {
            event.get("kind").and_then(Value::as_str) == Some("agent_update")
                && event
                    .get("update")
                    .and_then(|update| update.get("sessionUpdate"))
                    .and_then(Value::as_str)
                    == Some("agent_message_chunk")
        })
        .map(|event| {
            event
                .get("update")
                .and_then(|update| update.get("content"))
                .and_then(|content| content.get("text"))
                .and_then(Value::as_str)
        })
        .collect();
    ensure!(!answers.is_empty(), "turn did not contain an agent answer");
    answers
        .last()
        .copied()
        .flatten()
        .map(str::to_owned)
        .context("last agent answer did not contain text")
}

pub async fn attempt(
    host: &CloudHost,
    chat: &str,
    token: &str,
    request_id: Uuid,
) -> anyhow::Result<(StatusCode, Value)> {
    host.api_json(
        Method::GET,
        &format!("/api/cloud/chats/{chat}/attempt?request_id={request_id}"),
        token,
        None,
    )
    .await
}

pub async fn wait_attempt_finished(
    host: &CloudHost,
    chat: &str,
    token: &str,
    request_id: Uuid,
) -> anyhow::Result<Value> {
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        let (status, body) = attempt(host, chat, token, request_id).await?;
        ensure!(
            status == StatusCode::OK,
            "attempt rejected: {status} {body}"
        );
        if matches!(body["status"].as_str(), Some("saved" | "failed")) {
            return Ok(body);
        }
        ensure!(Instant::now() < deadline, "attempt did not finish");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

pub async fn connect_cloud_database(path: &Path) -> anyhow::Result<turso::Connection> {
    let text = path
        .to_str()
        .context("cloud database path is not valid UTF-8")?;
    let database = turso::Builder::new_local(text).build().await?;
    let connection = database.connect()?;
    connection.busy_timeout(Duration::from_secs(5))?;
    Ok(connection)
}

fn write_auth_config(root: &Path, smtp: &SmtpServer) -> anyhow::Result<PathBuf> {
    let config = root.join("hosted-auth.json");
    std::fs::write(
        &config,
        serde_json::to_vec(&json!({
            "public_origin":ORIGIN,
            "allowlist":["Allowed@Example.TEST",SECOND_EMAIL,RACE_EMAIL,CAPPED_EMAIL],
            "signing_key_env":"ACPC_E2E_SIGNING_KEY",
            "sender":"otp@example.test",
            "cloud_database":root.join("cloud.sqlite3"),
            "delivery":{
                "kind":"smtp",
                "hostname":"localhost",
                "port":smtp.port,
                "username_env":"ACPC_E2E_SMTP_USER",
                "password_env":"ACPC_E2E_SMTP_PASSWORD",
                "ca_certificate":smtp.certificate,
            },
        }))?,
    )?;
    Ok(config)
}

fn new_signing_key() -> String {
    format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple())
}

fn pinned_client() -> anyhow::Result<Client> {
    let mut headers = HeaderMap::new();
    headers.insert(HOST, HeaderValue::from_static(HOSTNAME));
    Ok(Client::builder()
        .default_headers(headers)
        .no_proxy()
        .http1_only()
        .connect_timeout(Duration::from_secs(5))
        .build()?)
}

#[cfg(unix)]
fn make_private(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700))
}

#[cfg(not(unix))]
fn make_private(_path: &Path) -> std::io::Result<()> {
    Ok(())
}
