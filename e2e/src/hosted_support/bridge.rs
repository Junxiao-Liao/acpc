use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, ensure};
use futures_util::{SinkExt, StreamExt};
use serde_json::Value;
use tokio::net::TcpStream;
use tokio::sync::{Mutex, mpsc};
use tokio::task::JoinHandle;
use tokio::time::timeout;
use tokio_tungstenite::{
    MaybeTlsStream, WebSocketStream,
    tungstenite::{Message, client::IntoClientRequest},
};
use uuid::Uuid;

use super::{HOSTNAME, ORIGIN, SmtpServer};

pub const OWNER_EMAIL: &str = "owner@example.test";
pub const TEST_P256_PRIV_HEX: &str =
    "0000000000000000000000000000000000000000000000000000000000000001";
pub const TEST_P256_PUB_B64: &str =
    "BGsX0fLhLEJH-Lzm5WOkQPJ3A32BLeszoPShOUXYmMKWT-NC4v4af5uO5-tKfA-eFivOM1drMV7Oy7ZAaDe_UfU";
pub const TEST_AUTH_B64: &str = "MDEyMzQ1Njc4OWFiY2RlZg";

const DEADLINE: Duration = Duration::from_secs(10);

pub struct VapidFixture {
    pub smtp: SmtpServer,
    config: PathBuf,
    signing_key: String,
}

impl VapidFixture {
    pub async fn open(root: &Path) -> anyhow::Result<Self> {
        make_private(root)?;
        let smtp = SmtpServer::start(root).await?;
        let config = root.join("auth.json");
        std::fs::write(
            &config,
            serde_json::to_vec(&serde_json::json!({
                "public_origin":ORIGIN,
                "allowlist":[OWNER_EMAIL, super::SECOND_EMAIL],
                "signing_key_env":"ACPC_E2E_SIGNING_KEY",
                "sender":"otp@example.test",
                "delivery":{
                    "kind":"smtp",
                    "hostname":"localhost",
                    "port":smtp.port,
                    "username_env":"ACPC_E2E_SMTP_USER",
                    "password_env":"ACPC_E2E_SMTP_PASSWORD",
                    "ca_certificate":smtp.certificate,
                },
                "cloud_database":root.join("cloud.sqlite3"),
                "vapid":{
                    "public_key":TEST_P256_PUB_B64,
                    "private_key_env":"ACPC_E2E_VAPID_PRIV",
                    "subject":"mailto:ops@example.test",
                    "allow_loopback_endpoints":true,
                },
            }))?,
        )?;
        Ok(Self {
            smtp,
            config,
            signing_key: new_signing_key(),
        })
    }

    pub async fn start(&self) -> anyhow::Result<super::HostedHost> {
        let extra_env = vec![(
            "ACPC_E2E_VAPID_PRIV".to_owned(),
            TEST_P256_PRIV_HEX.to_owned(),
        )];
        let command = super::host_command(&self.config, &self.signing_key, &[], &extra_env);
        let (process, address) = super::spawn_host(command).await?;
        super::HostedHost::new(process, address)
    }
}

pub type HostedSocket = WebSocketStream<MaybeTlsStream<TcpStream>>;

type BridgeSink = futures_util::stream::SplitSink<HostedSocket, Message>;

pub enum BridgeIncoming {
    Message(Value),
    Closed(String),
}

pub struct BridgeSocket {
    sink: Arc<Mutex<BridgeSink>>,
    incoming: mpsc::UnboundedReceiver<BridgeIncoming>,
    reader: JoinHandle<()>,
}

impl Drop for BridgeSocket {
    fn drop(&mut self) {
        self.reader.abort();
    }
}

pub async fn open_bridge_socket(
    host: &super::HostedHost,
    token: &str,
) -> anyhow::Result<HostedSocket> {
    let mut request = format!(
        "{}/api/remote-works/connect",
        host.base.replacen("http://", "ws://", 1)
    )
    .into_client_request()?;
    request.headers_mut().insert(
        reqwest::header::HOST,
        reqwest::header::HeaderValue::from_static(HOSTNAME),
    );
    request.headers_mut().insert(
        reqwest::header::AUTHORIZATION,
        format!("Bearer {token}").parse()?,
    );
    let (socket, response) = Box::pin(timeout(DEADLINE, tokio_tungstenite::connect_async(request)))
        .await
        .context("bridge websocket handshake timed out")??;
    ensure!(
        response.status() == reqwest::StatusCode::SWITCHING_PROTOCOLS,
        "bridge websocket rejected with {}",
        response.status()
    );
    Ok(socket)
}

impl BridgeSocket {
    pub async fn connect(host: &super::HostedHost, token: &str) -> anyhow::Result<Self> {
        let socket = open_bridge_socket(host, token).await?;
        let (sink, mut stream) = socket.split();
        let sink = Arc::new(Mutex::new(sink));
        let (sender, incoming) = mpsc::unbounded_channel();
        let reader = tokio::spawn(async move {
            loop {
                match stream.next().await {
                    Some(Ok(Message::Text(text))) => {
                        let parsed = serde_json::from_str::<Value>(&text)
                            .unwrap_or(Value::String(text.to_string()));
                        if sender.send(BridgeIncoming::Message(parsed)).is_err() {
                            return;
                        }
                    }
                    Some(Ok(Message::Close(Some(frame)))) => {
                        let _ = sender.send(BridgeIncoming::Closed(frame.reason.to_string()));
                        return;
                    }
                    Some(Ok(Message::Close(None)) | Err(_)) | None => {
                        let _ = sender.send(BridgeIncoming::Closed(String::new()));
                        return;
                    }
                    Some(Ok(_)) => {}
                }
            }
        });
        Ok(Self {
            sink,
            incoming,
            reader,
        })
    }

    pub async fn send_json(&self, message: &Value) -> anyhow::Result<()> {
        let text = serde_json::to_string(message)?;
        timeout(
            DEADLINE,
            self.sink.lock().await.send(Message::Text(text.into())),
        )
        .await
        .context("bridge websocket send timed out")??;
        Ok(())
    }

    pub async fn next_incoming(&mut self) -> anyhow::Result<BridgeIncoming> {
        timeout(DEADLINE, self.incoming.recv())
            .await
            .context("timed out waiting for bridge message")?
            .context("bridge reader channel closed")
    }

    pub async fn next_message(&mut self) -> anyhow::Result<Value> {
        match self.next_incoming().await? {
            BridgeIncoming::Message(value) => Ok(value),
            BridgeIncoming::Closed(reason) => {
                anyhow::bail!("bridge websocket closed unexpectedly {reason}")
            }
        }
    }

    pub async fn wait_closed(&mut self) -> anyhow::Result<String> {
        match self.next_incoming().await? {
            BridgeIncoming::Closed(reason) => Ok(reason),
            BridgeIncoming::Message(value) => {
                anyhow::bail!("unexpected bridge message before close: {value}")
            }
        }
    }
}

fn new_signing_key() -> String {
    format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple())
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
