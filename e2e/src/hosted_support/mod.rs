pub mod agent_turns;
pub mod bridge;
pub mod cloud_runtime;
mod feed;
pub mod public_address;
pub mod push;
mod raw;
mod smtp;
mod turns;

pub use feed::EventFeed;
pub use raw::RawResponse;
pub use smtp::{SmtpDelivery, SmtpServer, extract_otp};

use crate::{process::CliSession, resolve_acpc_host_bin};
use anyhow::{Context, ensure};
use reqwest::{
    Client, Response, StatusCode,
    header::{CACHE_CONTROL, CONTENT_TYPE, HOST, HeaderMap, HeaderValue},
};
use serde_json::{Value, json};
use std::{
    net::SocketAddr,
    path::{Path, PathBuf},
    time::Duration,
};
use tokio::time::timeout;
use uuid::Uuid;

pub const HOSTNAME: &str = "acpc.example.test";
pub const ORIGIN: &str = "https://acpc.example.test";
pub const EMAIL: &str = "allowed@example.test";
pub const SECOND_EMAIL: &str = "second@example.test";
pub const RACE_EMAIL: &str = "race@example.test";
pub const CAPPED_EMAIL: &str = "capped@example.test";
pub const SMTP_USER: &str = "fixture-user";
pub const SMTP_PASSWORD: &str = "fixture-password";
const SMTP_TIMEOUT: Duration = Duration::from_secs(10);
const DEADLINE: Duration = Duration::from_secs(40);

#[expect(
    clippy::print_stderr,
    reason = "a skipped scenario must be visible in the test runner output"
)]
pub fn cloud_enabled() -> bool {
    if std::env::var("ACPC_E2E_CLOUD_CATALOG").ok().as_deref() == Some("1") {
        return true;
    }
    eprintln!("skipping cloud catalog test: ACPC_E2E_CLOUD_CATALOG is not 1");
    false
}

pub struct HostedHost {
    process: CliSession,
    pub base: String,
    pub client: Client,
    address: SocketAddr,
}

pub struct HostedFixture {
    pub smtp: SmtpServer,
    config: PathBuf,
    signing_key: String,
}

impl HostedFixture {
    pub async fn auth(root: &Path) -> anyhow::Result<Self> {
        Self::open(root, None).await
    }

    pub async fn cloud(root: &Path) -> anyhow::Result<Self> {
        make_private(root)?;
        Self::open(root, Some(&root.join("cloud.sqlite3"))).await
    }

    async fn open(root: &Path, cloud_database: Option<&Path>) -> anyhow::Result<Self> {
        let smtp = SmtpServer::start(root).await?;
        let config = write_auth_config(
            root,
            &smtp,
            &[
                "Allowed@Example.TEST",
                SECOND_EMAIL,
                RACE_EMAIL,
                CAPPED_EMAIL,
            ],
            cloud_database,
        )?;
        Ok(Self {
            smtp,
            config,
            signing_key: new_signing_key(),
        })
    }

    pub async fn start(&self) -> anyhow::Result<HostedHost> {
        self.start_with(&[]).await
    }

    pub async fn start_with_secret_chats(&self, runtime: &Path) -> anyhow::Result<HostedHost> {
        self.start_with(&secret_chat_args(runtime)).await
    }

    pub async fn run_to_end(&self, extra_args: &[String]) -> anyhow::Result<std::process::Output> {
        let mut command = host_command(&self.config, &self.signing_key, extra_args, &[]);
        command.kill_on_drop(true);
        Ok(timeout(DEADLINE, command.output()).await??)
    }

    pub async fn start_with(&self, extra_args: &[String]) -> anyhow::Result<HostedHost> {
        let command = host_command(&self.config, &self.signing_key, extra_args, &[]);
        let (process, address) = spawn_host(command).await?;
        HostedHost::new(process, address)
    }
}

impl HostedHost {
    pub async fn start_and_login(root: &Path) -> anyhow::Result<(Self, String)> {
        Self::launch(root, &[], &[]).await
    }

    pub async fn start_secret_chat_host(
        root: &Path,
        runtime_config: &Path,
        extra_env: &[(String, String)],
    ) -> anyhow::Result<(Self, String)> {
        Self::launch(root, &secret_chat_args(runtime_config), extra_env).await
    }

    fn new(process: CliSession, address: SocketAddr) -> anyhow::Result<Self> {
        Ok(Self {
            process,
            base: format!("http://{address}"),
            client: pinned_client()?,
            address,
        })
    }

    async fn launch(
        root: &Path,
        extra_args: &[String],
        extra_env: &[(String, String)],
    ) -> anyhow::Result<(Self, String)> {
        let mut smtp = SmtpServer::start(root).await?;
        let config = write_auth_config(root, &smtp, &[EMAIL], None)?;
        let signing_key = new_signing_key();
        let command = host_command(&config, &signing_key, extra_args, extra_env);
        let (process, address) = spawn_host(command).await?;
        let host = Self::new(process, address)?;
        let requested = host
            .client
            .post(host.url("/api/auth/otp/request"))
            .timeout(SMTP_TIMEOUT)
            .json(&json!({"email":EMAIL}))
            .send()
            .await?;
        assert_eq!(requested.status(), StatusCode::ACCEPTED);
        let delivery = smtp.next_delivery().await?;
        ensure!(
            delivery.recipient.as_deref() == Some(EMAIL),
            "unexpected SMTP recipient"
        );
        ensure!(
            delivery.authenticated.as_deref() == Some(SMTP_USER),
            "unexpected SMTP authentication"
        );
        let code = extract_otp(&delivery.data)?;
        let body = json!({"email":EMAIL,"code":code});
        let verified = host.verify(&body).await?;
        assert_eq!(verified.status(), StatusCode::OK);
        let identity: Value = verified.json().await?;
        assert_eq!(identity.get("email"), Some(&json!(EMAIL)));
        let token = identity
            .get("token")
            .and_then(Value::as_str)
            .filter(|token| !token.is_empty())
            .context("missing native session token")?
            .to_owned();
        assert_eq!(host.verify(&body).await?.status(), StatusCode::UNAUTHORIZED);
        Ok((host, token))
    }

    pub async fn stop_as_an_operator(self) -> anyhow::Result<()> {
        if cfg!(unix) {
            self.process.interrupt();
            let stopped = self.process.wait_exit(20).await?;
            anyhow::ensure!(stopped.success(), "{}", stopped.stderr);
        }
        Ok(())
    }

    pub fn url(&self, path: &str) -> String {
        format!("{}{path}", self.base)
    }

    pub fn address(&self) -> SocketAddr {
        self.address
    }

    pub async fn raw_request(
        &self,
        method: &str,
        path: &str,
        headers: &[(&str, &str)],
        body: Option<&Value>,
    ) -> anyhow::Result<RawResponse> {
        raw::roundtrip(self.address, method, path, headers, body).await
    }

    pub async fn open_event_feed(
        &self,
        path: &str,
        headers: &[(&str, &str)],
    ) -> anyhow::Result<EventFeed> {
        let mut request = self.client.get(self.url(path));
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        let response = timeout(DEADLINE, request.send())
            .await
            .context("event feed request timed out")??;
        ensure!(
            response.status() == StatusCode::OK,
            "event feed rejected with {}",
            response.status()
        );
        ensure!(
            response
                .headers()
                .get(CACHE_CONTROL)
                .and_then(|value| value.to_str().ok())
                == Some("no-store"),
            "event feed missing no-store cache control"
        );
        ensure!(
            response
                .headers()
                .get(CONTENT_TYPE)
                .and_then(|value| value.to_str().ok())
                .is_some_and(|value| value.starts_with("text/event-stream")),
            "event feed is not text/event-stream"
        );
        Ok(EventFeed::new(response))
    }

    pub async fn stop(self) -> anyhow::Result<()> {
        let address = self.address;
        drop(self);
        timeout(DEADLINE, async {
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

    pub async fn api_json(
        &self,
        method: reqwest::Method,
        path: &str,
        token: &str,
        body: Option<&Value>,
    ) -> anyhow::Result<(StatusCode, Value)> {
        let mut request = self
            .client
            .request(method, self.url(path))
            .bearer_auth(token)
            .timeout(Duration::from_secs(10));
        if let Some(body) = body {
            request = request.json(body);
        }
        let response = request.send().await?;
        let status = response.status();
        let text = response.text().await?;
        let value = serde_json::from_str(&text).unwrap_or(Value::String(text));
        Ok((status, value))
    }

    async fn verify(&self, body: &Value) -> anyhow::Result<Response> {
        Ok(self
            .client
            .post(self.url("/api/auth/otp/verify"))
            .timeout(SMTP_TIMEOUT)
            .header("x-acpc-client", "native")
            .json(body)
            .send()
            .await?)
    }
}

fn secret_chat_args(runtime: &Path) -> [String; 2] {
    [
        "--secret-chat-runtime".to_owned(),
        runtime.display().to_string(),
    ]
}

const OTP_REQUEST_PATH: &str = "/api/auth/otp/request";

pub async fn raw_request_at(
    address: SocketAddr,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: Option<&Value>,
) -> anyhow::Result<RawResponse> {
    raw::roundtrip(address, method, path, headers, body).await
}

pub async fn otp_request(
    host: &HostedHost,
    email: &str,
    headers: &[(&str, &str)],
) -> anyhow::Result<u64> {
    let response = post_otp_request(host, email, headers).await?;
    ensure!(
        response.status == StatusCode::ACCEPTED,
        "unexpected OTP request status: {} {:?}",
        response.status,
        response.body
    );
    accepted_wait(response.body.as_ref())
}

pub async fn post_otp_request(
    host: &HostedHost,
    email: &str,
    headers: &[(&str, &str)],
) -> anyhow::Result<RawResponse> {
    let body = json!({"email":email});
    host.raw_request("POST", OTP_REQUEST_PATH, headers, Some(&body))
        .await
}

fn accepted_wait(body: Option<&Value>) -> anyhow::Result<u64> {
    let body = body.context("OTP request without an answer")?;
    let seconds = body["resend_after_seconds"]
        .as_u64()
        .context("OTP request answer without its wait")?;
    ensure!(
        *body == json!({"status":"accepted","resend_after_seconds":seconds}),
        "unexpected OTP request answer: {body}"
    );
    Ok(seconds)
}

pub async fn otp_verify(
    host: &HostedHost,
    email: &str,
    code: &str,
    headers: &[(&str, &str)],
) -> anyhow::Result<RawResponse> {
    host.raw_request(
        "POST",
        "/api/auth/otp/verify",
        headers,
        Some(&json!({"email":email,"code":code})),
    )
    .await
}

pub async fn native_auth(
    host: &HostedHost,
    smtp: &mut SmtpServer,
    email: &str,
) -> anyhow::Result<String> {
    otp_request(host, email, &[]).await?;
    let delivery: SmtpDelivery = smtp.next_delivery().await?;
    ensure!(
        delivery.recipient.as_deref() == Some(email),
        "unexpected SMTP recipient"
    );
    let code = extract_otp(&delivery.data)?;
    let response = otp_verify(host, email, &code, &[("X-ACPC-Client", "native")]).await?;
    ensure!(
        response.status == StatusCode::OK,
        "native verify rejected with {}",
        response.status
    );
    let body = response.body.context("missing native verify body")?;
    ensure!(
        body.get("email") == Some(&json!(email)),
        "unexpected verify identity"
    );
    let token = body
        .get("token")
        .and_then(Value::as_str)
        .filter(|token| !token.is_empty())
        .context("missing native session token")?;
    Ok(token.to_owned())
}

fn write_auth_config(
    root: &Path,
    smtp: &SmtpServer,
    allowlist: &[&str],
    cloud_database: Option<&Path>,
) -> anyhow::Result<PathBuf> {
    let config = root.join("hosted-auth.json");
    std::fs::write(
        &config,
        serde_json::to_vec(&json!({
            "public_origin":ORIGIN,
            "allowlist":allowlist,
            "signing_key_env":"ACPC_E2E_SIGNING_KEY",
            "sender":"otp@example.test",
            "cloud_database":cloud_database,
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

fn host_command(
    config: &Path,
    signing_key: &str,
    extra_args: &[String],
    extra_env: &[(String, String)],
) -> tokio::process::Command {
    let mut command = tokio::process::Command::new(resolve_acpc_host_bin());
    command
        .arg("--auth-config")
        .arg(config)
        .args(["--port", "0"])
        .args(extra_args)
        .env("ACPC_E2E_SIGNING_KEY", signing_key)
        .env("ACPC_E2E_SMTP_USER", SMTP_USER)
        .env("ACPC_E2E_SMTP_PASSWORD", SMTP_PASSWORD);
    for (name, value) in extra_env {
        command.env(name, value);
    }
    command
}

async fn spawn_host(command: tokio::process::Command) -> anyhow::Result<(CliSession, SocketAddr)> {
    let process = CliSession::spawn_command(command)?;
    process.wait_stdout("\n", 1, 10).await?;
    let stdout = process.stdout_so_far();
    let listener: SocketAddr = stdout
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
        listener.ip().is_loopback() && listener.port() != 0,
        "invalid loopback hosted listener"
    );
    Ok((process, listener))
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
