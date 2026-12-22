use acpc_e2e::{process::CliSession, resolve_acpc_host_bin};
use anyhow::{Context, bail, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use reqwest::{
    Client, Response, StatusCode,
    header::{HOST, HeaderMap, HeaderValue},
};
use serde_json::{Value, json};
use std::{
    net::SocketAddr,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream},
    task::JoinHandle,
    time::timeout,
};
use tokio_rustls::TlsAcceptor;
use uuid::Uuid;

pub const HOSTNAME: &str = "acpc.example.test";
const ORIGIN: &str = "https://acpc.example.test";
const EMAIL: &str = "allowed@example.test";
const SMTP_USER: &str = "fixture-user";
const SMTP_PASSWORD: &str = "fixture-password";
const SMTP_TIMEOUT: Duration = Duration::from_secs(10);

pub struct HostedHost {
    _process: CliSession,
    pub base: String,
    pub client: Client,
}

struct Smtp {
    delivery: JoinHandle<anyhow::Result<String>>,
    address: SocketAddr,
    certificate: PathBuf,
}

impl Drop for Smtp {
    fn drop(&mut self) {
        self.delivery.abort();
    }
}

impl Smtp {
    async fn start(root: &Path) -> anyhow::Result<Self> {
        let cert = rcgen::generate_simple_self_signed(vec!["localhost".into()])?;
        let certificate = root.join("fixture-smtp.pem");
        std::fs::write(&certificate, cert.cert.pem())?;
        let tls = rustls::ServerConfig::builder_with_provider(Arc::new(
            rustls::crypto::aws_lc_rs::default_provider(),
        ))
        .with_safe_default_protocol_versions()?
        .with_no_client_auth()
        .with_single_cert(
            vec![cert.cert.der().clone()],
            rustls::pki_types::PrivatePkcs8KeyDer::from(cert.signing_key.serialize_der()).into(),
        )?;
        let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
        let address = listener.local_addr()?;
        let acceptor = TlsAcceptor::from(Arc::new(tls));
        let delivery = tokio::spawn(async move {
            timeout(SMTP_TIMEOUT, async {
                let (socket, _) = listener.accept().await?;
                deliver(acceptor, socket).await
            })
            .await
            .context("timed out waiting for OTP delivery")?
        });
        Ok(Self {
            delivery,
            address,
            certificate,
        })
    }
}

async fn deliver(acceptor: TlsAcceptor, socket: TcpStream) -> anyhow::Result<String> {
    let mut io = BufReader::new(acceptor.accept(socket).await?);
    io.write_all(b"220 localhost fixture SMTP\r\n").await?;
    let mut line = String::new();
    let mut authenticated = false;
    let mut addressed = false;
    loop {
        line.clear();
        ensure!(
            io.read_line(&mut line).await? > 0,
            "SMTP closed before delivering OTP"
        );
        let command = line.trim_end();
        let upper = command.to_ascii_uppercase();
        let reply = if upper.starts_with("EHLO ") {
            "250-localhost\r\n250-AUTH PLAIN\r\n250 8BITMIME\r\n"
        } else if upper.starts_with("AUTH PLAIN ") {
            let fields = command
                .split_whitespace()
                .nth(2)
                .context("missing SMTP PLAIN credentials")?;
            let decoded = STANDARD.decode(fields)?;
            let expected = format!("\0{SMTP_USER}\0{SMTP_PASSWORD}");
            ensure!(
                decoded == expected.as_bytes(),
                "unexpected SMTP fixture credentials"
            );
            authenticated = true;
            "235 authentication successful\r\n"
        } else if upper.starts_with("MAIL FROM:") {
            ensure!(
                authenticated && command.contains("otp@example.test"),
                "unexpected SMTP sender"
            );
            "250 sender accepted\r\n"
        } else if upper.starts_with("RCPT TO:") {
            ensure!(
                authenticated && command.contains(EMAIL),
                "unexpected SMTP recipient"
            );
            addressed = true;
            "250 recipient accepted\r\n"
        } else if upper == "DATA" {
            ensure!(
                authenticated && addressed,
                "mail submitted before authentication and recipient"
            );
            io.write_all(b"354 end with dot\r\n").await?;
            let mut code = None;
            loop {
                line.clear();
                ensure!(
                    io.read_line(&mut line).await? > 0,
                    "SMTP closed during message"
                );
                let content = line.trim_end();
                if content == "." {
                    break;
                }
                if let Some(digits) = content
                    .strip_prefix("Your ACPC sign-in code is ")
                    .and_then(|value| value.strip_suffix('.'))
                {
                    ensure!(
                        digits.len() == 6 && digits.bytes().all(|b| b.is_ascii_digit()),
                        "unexpected OTP format"
                    );
                    ensure!(
                        code.replace(digits.to_owned()).is_none(),
                        "duplicate OTP line"
                    );
                }
            }
            io.write_all(b"250 message accepted\r\n").await?;
            return code.context("OTP missing in fixture mail");
        } else if upper == "NOOP" || upper == "RSET" {
            "250 OK\r\n"
        } else {
            bail!("unexpected SMTP command");
        };
        io.write_all(reply.as_bytes()).await?;
    }
}

impl HostedHost {
    #[allow(dead_code)]
    pub async fn start_and_login(root: &Path) -> anyhow::Result<(Self, String)> {
        Self::launch(root, &[], &[]).await
    }

    #[allow(dead_code)]
    pub async fn start_secret_chat_host(
        root: &Path,
        runtime_config: &Path,
        extra_env: &[(String, String)],
    ) -> anyhow::Result<(Self, String)> {
        let args = vec![
            "--secret-chat-runtime".to_owned(),
            runtime_config.display().to_string(),
        ];
        Self::launch(root, &args, extra_env).await
    }

    async fn launch(
        root: &Path,
        extra_args: &[String],
        extra_env: &[(String, String)],
    ) -> anyhow::Result<(Self, String)> {
        let mut smtp = Smtp::start(root).await?;
        let config = root.join("hosted-auth.json");
        std::fs::write(
            &config,
            serde_json::to_vec(&json!({
                "public_origin":ORIGIN,"allowlist":[EMAIL],"signing_key_env":"ACPC_E2E_SIGNING_KEY","sender":"otp@example.test",
                "delivery":{"kind":"smtp","hostname":"localhost","port":smtp.address.port(),"username_env":"ACPC_E2E_SMTP_USER","password_env":"ACPC_E2E_SMTP_PASSWORD","ca_certificate":smtp.certificate},
            }))?,
        )?;
        let mut command = tokio::process::Command::new(resolve_acpc_host_bin());
        command
            .arg("--auth-config")
            .arg(config)
            .args(["--port", "0"])
            .args(extra_args)
            .env(
                "ACPC_E2E_SIGNING_KEY",
                format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple()),
            )
            .env("ACPC_E2E_SMTP_USER", SMTP_USER)
            .env("ACPC_E2E_SMTP_PASSWORD", SMTP_PASSWORD);
        for (name, value) in extra_env {
            command.env(name, value);
        }
        let process = CliSession::spawn_command(command)?;
        process.wait_stdout("\n", 1, 10).await?;
        let stdout = process.stdout_so_far();
        let listener: SocketAddr = stdout
            .lines()
            .find_map(|line| line.strip_prefix("Listening: http://"))
            .context("hosted server did not print readiness")?
            .parse()?;
        ensure!(
            listener.ip().is_loopback() && listener.port() != 0,
            "invalid loopback hosted listener"
        );
        let base = format!("http://{listener}");
        let mut headers = HeaderMap::new();
        headers.insert(HOST, HeaderValue::from_static(HOSTNAME));
        let client = Client::builder()
            .default_headers(headers)
            .no_proxy()
            .http1_only()
            .connect_timeout(Duration::from_secs(5))
            .build()?;
        let host = Self {
            _process: process,
            base,
            client,
        };
        let requested = host
            .client
            .post(host.url("/api/auth/otp/request"))
            .timeout(SMTP_TIMEOUT)
            .json(&json!({"email":EMAIL}))
            .send()
            .await?;
        assert_eq!(requested.status(), StatusCode::ACCEPTED);
        let code = (&mut smtp.delivery).await??;
        let body = json!({"email":EMAIL,"code":code});
        let verified = host.verify(&body).await?;
        assert_eq!(verified.status(), StatusCode::OK);
        let identity: Value = verified.json().await?;
        assert_eq!(identity["email"], EMAIL);
        let token = identity["token"]
            .as_str()
            .filter(|token| !token.is_empty())
            .context("missing native session token")?
            .to_owned();
        assert_eq!(host.verify(&body).await?.status(), StatusCode::UNAUTHORIZED);
        Ok((host, token))
    }

    pub fn url(&self, path: &str) -> String {
        format!("{}{path}", self.base)
    }

    #[allow(dead_code)]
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
