use crate::waiting::LONGEST_WAIT;
use std::time::Duration;

use anyhow::{Context, ensure};
use tokio::io::{AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio::time::timeout;

const PUSH_TIMEOUT: Duration = LONGEST_WAIT;
const MAX_HEAD_BYTES: usize = 16 * 1024;
const MAX_BODY_BYTES: usize = 1024 * 1024;

#[derive(Debug)]
pub struct PushDelivery {
    pub authorization: String,
    pub encoding: String,
    pub ttl: String,
    pub topic: String,
    pub body_len: usize,
}

pub struct PushReceiver {
    deliveries: mpsc::UnboundedReceiver<PushDelivery>,
    accept_loop: JoinHandle<()>,
    pub port: u16,
}

impl Drop for PushReceiver {
    fn drop(&mut self) {
        self.accept_loop.abort();
    }
}

impl PushReceiver {
    pub async fn start() -> anyhow::Result<Self> {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
        let port = listener.local_addr()?.port();
        let (sender, deliveries) = mpsc::unbounded_channel();
        let accept_loop = tokio::spawn(async move {
            loop {
                match listener.accept().await {
                    Ok((socket, _)) => {
                        let sender = sender.clone();
                        tokio::spawn(async move {
                            let _ = handle_connection(socket, sender).await;
                        });
                    }
                    Err(_) => return,
                }
            }
        });
        Ok(Self {
            deliveries,
            accept_loop,
            port,
        })
    }

    pub async fn next_delivery(&mut self) -> anyhow::Result<PushDelivery> {
        timeout(PUSH_TIMEOUT, self.deliveries.recv())
            .await
            .context("timed out waiting for web push delivery")?
            .context("push delivery channel closed")
    }
}

async fn handle_connection(
    socket: TcpStream,
    sender: mpsc::UnboundedSender<PushDelivery>,
) -> anyhow::Result<()> {
    let mut reader = BufReader::new(socket);
    let mut head = Vec::new();
    read_head(&mut reader, &mut head).await?;
    let text = String::from_utf8_lossy(&head).into_owned();
    let mut lines = text.split("\r\n");
    let request_line = lines.next().unwrap_or("");
    ensure!(
        request_line.starts_with("POST "),
        "unexpected push request line {request_line:?}"
    );
    let mut authorization = String::new();
    let mut encoding = String::new();
    let mut ttl = String::new();
    let mut topic = String::new();
    let mut content_length = 0_usize;
    for line in lines {
        if line.is_empty() {
            break;
        }
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        let name = name.trim().to_ascii_lowercase();
        let value = value.trim();
        match name.as_str() {
            "authorization" => authorization = value.to_owned(),
            "content-encoding" => encoding = value.to_owned(),
            "ttl" => ttl = value.to_owned(),
            "topic" => topic = value.to_owned(),
            "content-length" => {
                content_length = value.parse().context("invalid push content-length")?;
            }
            _ => {}
        }
    }
    ensure!(content_length <= MAX_BODY_BYTES, "oversized push body");
    let mut body = vec![0_u8; content_length];
    reader.read_exact(&mut body).await?;
    let delivery = PushDelivery {
        authorization,
        encoding,
        ttl,
        topic,
        body_len: body.len(),
    };
    let _ = sender.send(delivery);
    let mut stream = reader.into_inner();
    stream
        .write_all(b"HTTP/1.1 201 Created\r\ncontent-length: 0\r\nconnection: close\r\n\r\n")
        .await?;
    stream.flush().await?;
    Ok(())
}

async fn read_head(reader: &mut BufReader<TcpStream>, head: &mut Vec<u8>) -> anyhow::Result<()> {
    let mut byte = [0_u8; 1];
    loop {
        ensure!(
            reader.read_exact(&mut byte).await.is_ok(),
            "push connection closed inside request head"
        );
        head.push(byte[0]);
        if head.len() >= 4 && head.get(head.len() - 4..) == Some(b"\r\n\r\n") {
            return Ok(());
        }
        ensure!(head.len() <= MAX_HEAD_BYTES, "oversized push request head");
    }
}
