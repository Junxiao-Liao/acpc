use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, bail, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Semaphore, mpsc};
use tokio::task::JoinHandle;
use tokio::time::timeout;
use tokio_rustls::TlsAcceptor;

use super::{SMTP_PASSWORD, SMTP_TIMEOUT, SMTP_USER};

#[derive(Debug)]
pub struct SmtpDelivery {
    pub recipient: Option<String>,
    pub authenticated: Option<String>,
    pub data: String,
}

pub struct SmtpServer {
    refusals: Arc<Semaphore>,
    deliveries: mpsc::UnboundedReceiver<SmtpDelivery>,
    accept_loop: JoinHandle<()>,
    pub port: u16,
    pub certificate: PathBuf,
}

impl Drop for SmtpServer {
    fn drop(&mut self) {
        self.accept_loop.abort();
    }
}

impl SmtpServer {
    pub async fn start(root: &Path) -> anyhow::Result<Self> {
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
        let port = listener.local_addr()?.port();
        let acceptor = TlsAcceptor::from(Arc::new(tls));
        let (sender, deliveries) = mpsc::unbounded_channel();
        let refusals = Arc::new(Semaphore::new(0));
        let to_refuse = Arc::clone(&refusals);
        let accept_loop = tokio::spawn(async move {
            loop {
                let accepted = listener.accept().await;
                match accepted {
                    Ok((socket, _)) => {
                        let acceptor = acceptor.clone();
                        let sender = sender.clone();
                        let to_refuse = Arc::clone(&to_refuse);
                        tokio::spawn(async move {
                            let _ = handle_connection(acceptor, socket, sender, &to_refuse).await;
                        });
                    }
                    Err(_) => return,
                }
            }
        });
        Ok(Self {
            refusals,
            deliveries,
            accept_loop,
            port,
            certificate,
        })
    }

    pub fn refuse_next_mail(&self) {
        self.refusals.add_permits(1);
    }

    pub async fn next_delivery(&mut self) -> anyhow::Result<SmtpDelivery> {
        timeout(SMTP_TIMEOUT, self.deliveries.recv())
            .await
            .context("timed out waiting for SMTP delivery")?
            .context("SMTP delivery channel closed")
    }

    pub async fn expect_no_delivery(&mut self, window: Duration) -> anyhow::Result<()> {
        match timeout(window, self.deliveries.recv()).await {
            Err(_) => Ok(()),
            Ok(Some(delivery)) => bail!(
                "unexpected SMTP delivery to {:?}",
                delivery.recipient.unwrap_or_default()
            ),
            Ok(None) => bail!("SMTP delivery channel closed"),
        }
    }

    pub fn drain(&mut self) -> Vec<SmtpDelivery> {
        let mut drained = Vec::new();
        while let Ok(delivery) = self.deliveries.try_recv() {
            drained.push(delivery);
        }
        drained
    }
}

type TlsReader = BufReader<tokio_rustls::server::TlsStream<TcpStream>>;

async fn write_line(io: &mut TlsReader, text: &str) -> anyhow::Result<()> {
    io.write_all(text.as_bytes()).await?;
    io.write_all(b"\r\n").await?;
    Ok(())
}

async fn read_line(io: &mut TlsReader, line: &mut String) -> anyhow::Result<String> {
    line.clear();
    ensure!(io.read_line(line).await? > 0, "SMTP connection closed");
    Ok(line.trim_end().to_owned())
}

async fn accept_auth_plain(
    io: &mut TlsReader,
    command: &str,
    line: &mut String,
) -> anyhow::Result<Option<String>> {
    let payload = match command.splitn(3, ' ').nth(2) {
        Some(inline) if !inline.is_empty() => inline.to_owned(),
        _ => {
            io.write_all(b"334 \r\n").await?;
            read_line(io, line).await?
        }
    };
    let decoded = STANDARD.decode(payload.trim()).unwrap_or_default();
    let decoded = String::from_utf8_lossy(&decoded).into_owned();
    let pieces: Vec<&str> = decoded.split('\x00').collect();
    let username = pieces
        .len()
        .checked_sub(2)
        .and_then(|index| pieces.get(index).copied())
        .unwrap_or("");
    let password = pieces.last().copied().unwrap_or("");
    if username == SMTP_USER && password == SMTP_PASSWORD {
        write_line(io, "235 authentication successful").await?;
        Ok(Some(username.to_owned()))
    } else {
        write_line(io, "535 authentication rejected").await?;
        Ok(None)
    }
}

async fn receive_message_data(io: &mut TlsReader, line: &mut String) -> anyhow::Result<String> {
    write_line(io, "354 end with termination sequence").await?;
    let mut data = Vec::new();
    loop {
        let content = read_line(io, line).await?;
        if content == "." {
            break;
        }
        data.push(content.strip_prefix('.').unwrap_or(&content).to_owned());
    }
    write_line(io, "250 accepted").await?;
    Ok(data.join("\n"))
}

async fn handle_connection(
    acceptor: TlsAcceptor,
    socket: TcpStream,
    sender: mpsc::UnboundedSender<SmtpDelivery>,
    to_refuse: &Semaphore,
) -> anyhow::Result<()> {
    let mut io = BufReader::new(acceptor.accept(socket).await?);
    write_line(&mut io, "220 localhost test service").await?;
    let mut recipient: Option<String> = None;
    let mut authenticated: Option<String> = None;
    let mut line = String::new();
    loop {
        let command = read_line(&mut io, &mut line).await?;
        let upper = command.to_ascii_uppercase();
        if upper.starts_with("EHLO") || upper.starts_with("HELO") {
            io.write_all(b"250-localhost\r\n250-AUTH PLAIN\r\n250 8BITMIME\r\n")
                .await?;
        } else if upper.starts_with("AUTH PLAIN") {
            if let Some(username) = accept_auth_plain(&mut io, &command, &mut line).await? {
                authenticated = Some(username);
            }
        } else if upper.starts_with("MAIL FROM:") || upper == "NOOP" {
            write_line(&mut io, "250 accepted").await?;
        } else if upper.starts_with("RCPT TO:") {
            recipient = Some(extract_recipient(&command));
            write_line(&mut io, "250 accepted").await?;
        } else if upper == "DATA"
            && let Ok(refusal) = to_refuse.try_acquire()
        {
            refusal.forget();
            write_line(&mut io, "451 try again later").await?;
        } else if upper == "DATA" {
            let data = receive_message_data(&mut io, &mut line).await?;
            let delivery = SmtpDelivery {
                recipient: recipient.clone(),
                authenticated: authenticated.clone(),
                data,
            };
            let _ = sender.send(delivery);
        } else if upper == "RSET" {
            recipient = None;
            write_line(&mut io, "250 accepted").await?;
        } else if upper == "QUIT" {
            write_line(&mut io, "221 closing").await?;
            return Ok(());
        } else {
            write_line(&mut io, "502 unsupported").await?;
        }
    }
}

fn extract_recipient(command: &str) -> String {
    if let Some(start) = command.find('<')
        && let Some(end) = command[start..].find('>')
    {
        return command[start + 1..start + end].to_owned();
    }
    command
        .split_once(':')
        .map_or_default(|(_, rest)| rest.trim().to_owned())
}

pub fn extract_otp(data: &str) -> anyhow::Result<String> {
    let pattern = regex::Regex::new(r"\b(\d{6})\b")?;
    let capture = pattern
        .captures(data)
        .and_then(|captures| captures.get(1))
        .context("SMTP delivery did not contain a six digit code")?;
    Ok(capture.as_str().to_owned())
}
