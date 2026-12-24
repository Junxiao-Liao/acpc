pub use crate::onboarding::support::*;
pub use std::sync::Arc;
pub use std::sync::atomic::{AtomicUsize, Ordering};

use tokio::io::{AsyncReadExt, AsyncWriteExt};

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
    pub chunk_delay_ms: u64,
    pub send_content_length: bool,
}

pub struct ChunkedHttpServer {
    pub url: String,
    task: tokio::task::JoinHandle<()>,
    written: Arc<AtomicUsize>,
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
        let task = tokio::spawn(async move {
            loop {
                let accepted = listener.accept().await;
                let Ok((mut stream, _)) = accepted else {
                    return;
                };
                let routes = Arc::clone(&routes);
                let written = Arc::clone(&server_written);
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
                        .map(|line| String::from_utf8_lossy(line).into_owned())
                        .unwrap_or_default();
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
                    let _ = stream.shutdown().await;
                });
            }
        });
        Ok(Self {
            url: format!("http://127.0.0.1:{port}"),
            task,
            written,
        })
    }

    pub fn written_bytes(&self) -> usize {
        self.written.load(Ordering::SeqCst)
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
    while offset < route.body.len() {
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
        if route.chunk_delay_ms > 0 {
            tokio::time::sleep(std::time::Duration::from_millis(route.chunk_delay_ms)).await;
        }
    }
}

pub fn noisy_update_script(path: &Path, noise_bytes: usize) -> anyhow::Result<()> {
    let alphabet = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789/+";
    let mut state = 0x9e3779b97f4a7c15u64;
    let mut body = String::from("#!/bin/sh\necho 'acpc 9.9.9-test'\nexit 0\n");
    let mut column = 0usize;
    body.push('#');
    for _ in 0..noise_bytes {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        body.push(alphabet[(state as usize) % alphabet.len()] as char);
        column += 1;
        if column == 117 {
            body.push_str("\n#");
            column = 0;
        }
    }
    body.push('\n');
    executable_script(path, &body)
}

pub fn release_routes(
    asset_name: &str,
    archive_bytes: Vec<u8>,
    chunk_size: usize,
    chunk_delay_ms: u64,
) -> Vec<ChunkedRoute> {
    let digest = sha256_hex(&archive_bytes);
    vec![
        ChunkedRoute {
            path: format!("/download/9.9.9-test/{asset_name}"),
            body: ChunkedBody::Bytes(archive_bytes),
            chunk_size,
            chunk_delay_ms,
            send_content_length: true,
        },
        ChunkedRoute {
            path: "/download/9.9.9-test/SHA256SUMS.txt".into(),
            body: ChunkedBody::Bytes(format!("{digest}  {asset_name}\n").into_bytes()),
            chunk_size: 1024,
            chunk_delay_ms: 0,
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

pub fn percent_below_100(output: &str) -> bool {
    regex::Regex::new(r"(?:^|[^0-9])(?P<percent>[0-9]{1,2})%")
        .expect("regex")
        .captures_iter(output)
        .filter_map(|capture| capture.name("percent"))
        .filter_map(|capture| capture.as_str().parse::<u8>().ok())
        .any(|percent| percent < 100)
}

pub fn noisy_tar_archive(
    world: &AcpcWorld,
    asset_name: &str,
    noise_bytes: usize,
) -> anyhow::Result<Vec<u8>> {
    let staging = world.path("progress-update-staging");
    std::fs::create_dir_all(&staging)?;
    noisy_update_script(&staging.join("acpc"), noise_bytes)?;
    let archive_path = world.path(asset_name);
    create_tar_gz(&archive_path, &staging, "acpc")?;
    Ok(std::fs::read(&archive_path)?)
}
