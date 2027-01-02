pub use crate::onboarding::support::*;
pub use std::sync::Arc;
pub use std::sync::atomic::{AtomicUsize, Ordering};

use acpc_e2e::waiting::wait_until;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
pub use tokio::sync::Notify;

pub enum ChunkedBody {
    Bytes(Vec<u8>),
    Zeros { len: usize },
}

impl ChunkedBody {
    fn len(&self) -> usize {
        match self {
            Self::Bytes(bytes) => bytes.len(),
            Self::Zeros { len } => *len,
        }
    }
}

pub struct ChunkedRoute {
    pub path: String,
    pub body: ChunkedBody,
    pub chunk_size: usize,
    pub second_half_gate: Option<Arc<Notify>>,
    pub send_content_length: bool,
}

pub struct ChunkedHttpServer {
    pub url: String,
    task: tokio::task::JoinHandle<()>,
    written: Arc<AtomicUsize>,
    ended_bodies: Arc<AtomicUsize>,
}

impl ChunkedHttpServer {
    pub async fn start(routes: Vec<ChunkedRoute>) -> anyhow::Result<Self> {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let port = listener.local_addr()?.port();
        let routes = Arc::new(
            routes
                .into_iter()
                .map(|route| (route.path.clone(), route))
                .collect::<std::collections::HashMap<_, _>>(),
        );
        let written = Arc::new(AtomicUsize::new(0));
        let server_written = Arc::clone(&written);
        let ended_bodies = Arc::new(AtomicUsize::new(0));
        let server_ended_bodies = Arc::clone(&ended_bodies);
        let task = tokio::spawn(async move {
            loop {
                let accepted = listener.accept().await;
                let Ok((mut stream, _)) = accepted else {
                    return;
                };
                let routes = Arc::clone(&routes);
                let written = Arc::clone(&server_written);
                let ended_bodies = Arc::clone(&server_ended_bodies);
                tokio::spawn(async move {
                    let mut head = Vec::new();
                    let mut byte = [0u8; 1];
                    while !head.ends_with(b"\r\n\r\n") && head.len() < 64 * 1024 {
                        match stream.read(&mut byte).await {
                            Ok(0) => return,
                            Ok(_) => head.push(byte[0]),
                            Err(_) => return,
                        }
                    }
                    let request_line = head
                        .split(|byte| *byte == b'\n')
                        .next()
                        .map_or_default(|line| String::from_utf8_lossy(line).into_owned());
                    let path = request_line
                        .split_whitespace()
                        .nth(1)
                        .unwrap_or("/")
                        .split('?')
                        .next()
                        .unwrap_or("/")
                        .to_owned();
                    let Some(route) = routes.get(&path) else {
                        let _ = stream
                            .write_all(
                                b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                            )
                            .await;
                        return;
                    };
                    let response = if route.send_content_length {
                        format!(
                            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            route.body.len()
                        )
                        .into_bytes()
                    } else {
                        b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n".to_vec()
                    };
                    if stream.write_all(&response).await.is_err() {
                        return;
                    }
                    write_chunked_body(&mut stream, route, written).await;
                    ended_bodies.fetch_add(1, Ordering::SeqCst);
                    let _ = stream.shutdown().await;
                });
            }
        });
        Ok(Self {
            url: format!("http://127.0.0.1:{port}"),
            task,
            written,
            ended_bodies,
        })
    }

    pub async fn written_bytes_once_a_body_ended(&self) -> anyhow::Result<usize> {
        wait_until("the end of the answer of the download server", async || {
            let ended = self.ended_bodies.load(Ordering::SeqCst);
            anyhow::ensure!(ended > 0, "no answer ended");
            Ok(self.written.load(Ordering::SeqCst))
        })
        .await
    }
}

impl Drop for ChunkedHttpServer {
    fn drop(&mut self) {
        self.task.abort();
    }
}

async fn write_chunked_body(
    stream: &mut tokio::net::TcpStream,
    route: &ChunkedRoute,
    written: Arc<AtomicUsize>,
) {
    let chunk_size = route.chunk_size.clamp(1, 1024 * 1024);
    let zeroes = vec![0u8; chunk_size];
    let mut offset = 0usize;
    let half = route.body.len() / 2;
    let mut closed_gate = route.second_half_gate.as_ref();
    while offset < route.body.len() {
        if offset >= half
            && let Some(gate) = closed_gate.take()
        {
            gate.notified().await;
        }
        let end = (offset + chunk_size).min(route.body.len());
        let result = match &route.body {
            ChunkedBody::Bytes(bytes) => stream.write_all(&bytes[offset..end]).await,
            ChunkedBody::Zeros { .. } => {
                let width = end - offset;
                stream.write_all(&zeroes[..width.min(zeroes.len())]).await
            }
        };
        if result.is_err() {
            return;
        }
        written.fetch_add(end - offset, Ordering::SeqCst);
        offset = end;
    }
}

pub fn release_routes(
    asset_name: &str,
    archive_bytes: Vec<u8>,
    chunk_size: usize,
    second_half_gate: Option<Arc<Notify>>,
) -> Vec<ChunkedRoute> {
    let digest = sha256_hex(&archive_bytes);
    vec![
        ChunkedRoute {
            path: format!("/download/9.9.9-test/{asset_name}"),
            body: ChunkedBody::Bytes(archive_bytes),
            chunk_size,
            second_half_gate,
            send_content_length: true,
        },
        ChunkedRoute {
            path: "/download/9.9.9-test/SHA256SUMS.txt".into(),
            body: ChunkedBody::Bytes(format!("{digest}  {asset_name}\n").into_bytes()),
            chunk_size: 1024,
            second_half_gate: None,
            send_content_length: true,
        },
    ]
}

pub fn install_script_path(name: &str) -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("workspace root")
        .join("scripts/install")
        .join(name)
}

pub async fn let_the_download_end_once_it_shows_a_percentage(
    pty: &acpc_e2e::pty::PtySessionHandle,
    second_half_gate: &Notify,
) -> anyhow::Result<()> {
    pty.wait_until_screen("a percentage below 100", percent_below_100)
        .await?;
    second_half_gate.notify_one();
    Ok(())
}

pub fn percent_below_100(output: &str) -> bool {
    regex::Regex::new(r"(?:^|[^0-9])(?P<percent>[0-9]{1,2})%")
        .expect("regex")
        .captures_iter(output)
        .filter_map(|capture| capture.name("percent"))
        .filter_map(|capture| capture.as_str().parse::<u8>().ok())
        .any(|percent| percent < 100)
}

pub fn has_redraw_carriage_return(output: &str) -> bool {
    let bytes = output.as_bytes();
    bytes
        .iter()
        .enumerate()
        .any(|(index, byte)| *byte == b'\r' && bytes.get(index + 1) != Some(&b'\n'))
}

pub fn redraws_one_status_line(output: &str) -> bool {
    let returns_to_line_start = has_redraw_carriage_return(output) || output.contains("\x1b[1G");
    let clears_line = output.contains("\x1b[K") || output.contains("\x1b[2K");
    returns_to_line_start && clears_line
}
