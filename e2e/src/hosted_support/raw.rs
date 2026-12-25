use std::net::{IpAddr, SocketAddr};
use std::time::Duration;

use anyhow::{Context, ensure};
use reqwest::StatusCode;
use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpSocket, TcpStream};
use tokio::time::timeout;

use super::HOSTNAME;

const RAW_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug)]
pub struct RawResponse {
    pub status: StatusCode,
    pub body: Option<Value>,
    pub headers: Vec<(String, String)>,
}

impl RawResponse {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }
}

pub(super) async fn roundtrip(
    address: SocketAddr,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: Option<&Value>,
) -> anyhow::Result<RawResponse> {
    timeout(RAW_TIMEOUT, async {
        let stream = TcpStream::connect(address).await?;
        exchange(stream, method, path, headers, body).await
    })
    .await
    .context("raw request timed out")?
}

pub(super) async fn roundtrip_from(
    source: IpAddr,
    address: SocketAddr,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: Option<&Value>,
) -> anyhow::Result<RawResponse> {
    timeout(RAW_TIMEOUT, async {
        let socket = TcpSocket::new_v4()?;
        socket.bind(SocketAddr::new(source, 0))?;
        let stream = socket.connect(address).await?;
        exchange(stream, method, path, headers, body).await
    })
    .await
    .context("raw request timed out")?
}

async fn exchange(
    mut stream: TcpStream,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: Option<&Value>,
) -> anyhow::Result<RawResponse> {
    let encoded = body.map(serde_json::to_vec).transpose()?;
    let mut head = format!("{method} {path} HTTP/1.1\r\n");
    if !headers
        .iter()
        .any(|(name, _)| name.eq_ignore_ascii_case("host"))
    {
        head.push_str(&format!("Host: {HOSTNAME}\r\n"));
    }
    if encoded.is_some() {
        head.push_str("Content-Type: application/json\r\n");
    }
    for (name, value) in headers {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    if let Some(encoded) = &encoded {
        head.push_str(&format!("Content-Length: {}\r\n", encoded.len()));
    }
    head.push_str("Connection: close\r\n\r\n");
    let request = [head.into_bytes(), encoded.unwrap_or_default()].concat();
    stream.write_all(&request).await?;
    stream.flush().await?;
    let mut reader = BufReader::new(stream);
    let status_line = read_head_line(&mut reader).await?;
    let status = parse_status(&status_line)?;
    let mut response_headers = Vec::new();
    loop {
        let line = read_head_line(&mut reader).await?;
        if line.is_empty() {
            break;
        }
        let (name, value) = line.split_once(':').context("malformed response header")?;
        response_headers.push((name.trim().to_ascii_lowercase(), value.trim().to_owned()));
    }
    let bytes = read_body(&mut reader, &response_headers, status).await?;
    let parsed = parse_body(&bytes);
    Ok(RawResponse {
        status,
        body: parsed,
        headers: response_headers,
    })
}

async fn read_head_line(reader: &mut BufReader<TcpStream>) -> anyhow::Result<String> {
    let mut bytes = Vec::new();
    loop {
        let mut byte = [0_u8; 1];
        ensure!(
            reader.read_exact(&mut byte).await.is_ok(),
            "connection closed inside response head"
        );
        if byte[0] == b'\n' {
            if bytes.last() == Some(&b'\r') {
                bytes.pop();
            }
            return Ok(String::from_utf8_lossy(&bytes).into_owned());
        }
        bytes.push(byte[0]);
        ensure!(bytes.len() <= 16 * 1024, "oversized response head line");
    }
}

fn parse_status(line: &str) -> anyhow::Result<StatusCode> {
    let mut parts = line.splitn(3, ' ');
    let version = parts.next().unwrap_or("");
    ensure!(
        version.starts_with("HTTP/"),
        "malformed status line {line:?}"
    );
    let code: u16 = parts
        .next()
        .and_then(|value| value.parse().ok())
        .context("missing status code")?;
    Ok(StatusCode::from_u16(code)?)
}

fn header_value<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.as_str())
}

async fn read_body(
    reader: &mut BufReader<TcpStream>,
    headers: &[(String, String)],
    status: StatusCode,
) -> anyhow::Result<Vec<u8>> {
    if status == StatusCode::NO_CONTENT
        || status == StatusCode::NOT_MODIFIED
        || status.is_informational()
    {
        return Ok(Vec::new());
    }
    if let Some(length) = header_value(headers, "content-length") {
        let length: usize = length.parse().context("invalid content-length")?;
        let mut bytes = vec![0_u8; length];
        reader.read_exact(&mut bytes).await?;
        return Ok(bytes);
    }
    if header_value(headers, "transfer-encoding")
        .is_some_and(|value| value.to_ascii_lowercase().contains("chunked"))
    {
        return read_chunked(reader).await;
    }
    let mut bytes = Vec::new();
    reader.read_to_end(&mut bytes).await?;
    Ok(bytes)
}

async fn read_chunked(reader: &mut BufReader<TcpStream>) -> anyhow::Result<Vec<u8>> {
    let mut body = Vec::new();
    loop {
        let size_line = read_head_line(reader).await?;
        let size_text = size_line.split(';').next().unwrap_or("").trim();
        let size = usize::from_str_radix(size_text, 16).context("invalid chunk size")?;
        if size == 0 {
            loop {
                let trailer = read_head_line(reader).await?;
                if trailer.is_empty() {
                    return Ok(body);
                }
            }
        }
        let start = body.len();
        body.resize(start + size, 0);
        let Some(slice) = body.get_mut(start..) else {
            anyhow::bail!("chunk buffer resize failed");
        };
        reader.read_exact(slice).await?;
        let mut ending = [0_u8; 2];
        reader.read_exact(&mut ending).await?;
        ensure!(&ending == b"\r\n", "malformed chunk ending");
    }
}

fn parse_body(bytes: &[u8]) -> Option<Value> {
    if bytes.is_empty() {
        return None;
    }
    match serde_json::from_slice(bytes) {
        Ok(value) => Some(value),
        Err(_) => Some(Value::String(String::from_utf8_lossy(bytes).into_owned())),
    }
}
