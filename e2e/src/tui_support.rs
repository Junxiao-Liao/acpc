#![allow(dead_code)]

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::pty::PtySessionHandle;
use sha2::Digest;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

pub const ESC: &[u8] = b"\x1b[27u";
pub const ENTER: &[u8] = b"\r";
pub const CTRL_C: &[u8] = b"\x03";
pub const TAB: &[u8] = b"\t";
pub const SHIFT_TAB: &[u8] = b"\x1b[Z";
pub const UP: &[u8] = b"\x1b[A";
pub const DOWN: &[u8] = b"\x1b[B";
pub const RIGHT: &[u8] = b"\x1b[C";
pub const LEFT: &[u8] = b"\x1b[D";

pub async fn settle(millis: u64) {
    tokio::time::sleep(Duration::from_millis(millis)).await;
}

pub fn focused_row_text(screen: &str, label: &str) -> Option<String> {
    screen
        .lines()
        .find(|line| line.contains('▸') && line.contains(label))
        .map(str::to_owned)
}

pub async fn focus_row_down(
    pty: &PtySessionHandle,
    label: &str,
    max_steps: usize,
) -> anyhow::Result<String> {
    for _ in 0..max_steps {
        if let Some(row) = focused_row_text(&pty.screen_text(), label) {
            return Ok(row);
        }
        pty.write(DOWN)?;
        settle(60).await;
    }
    if let Some(row) = focused_row_text(&pty.screen_text(), label) {
        return Ok(row);
    }
    anyhow::bail!(
        "row {label:?} did not receive focus after {max_steps} down steps; screen:\n{}",
        pty.screen_text()
    )
}

pub async fn wait_screen(
    pty: &PtySessionHandle,
    needle: &str,
    timeout_secs: u64,
) -> anyhow::Result<()> {
    pty.wait_for_text(needle, timeout_secs).await
}

pub async fn wait_screen_clear(
    pty: &PtySessionHandle,
    markers: &[&str],
    timeout_secs: u64,
) -> anyhow::Result<()> {
    let deadline = Instant::now() + Duration::from_secs(timeout_secs);
    loop {
        let screen = pty.screen_text();
        if markers.iter().all(|marker| !screen.contains(marker)) {
            return Ok(());
        }
        if Instant::now() >= deadline {
            anyhow::bail!("timed out waiting for screen to clear {markers:?}; screen:\n{screen}");
        }
        settle(25).await;
    }
}

pub fn assert_screen(pty: &PtySessionHandle, needle: &str) {
    let screen = pty.screen_text();
    assert!(
        screen.contains(needle),
        "missing {needle:?} on screen; screen:\n{screen}"
    );
}

pub fn assert_screen_absent(pty: &PtySessionHandle, needle: &str) {
    let screen = pty.screen_text();
    assert!(
        !screen.contains(needle),
        "unexpected {needle:?} on screen; screen:\n{screen}"
    );
}

pub async fn close_overlay_with_esc(pty: &PtySessionHandle, marker: &str) -> anyhow::Result<()> {
    for _ in 0..5 {
        if !pty.screen_text().contains(marker) {
            return Ok(());
        }
        pty.write(ESC)?;
        settle(300).await;
    }
    if pty.screen_text().contains(marker) {
        anyhow::bail!(
            "overlay marker {marker:?} still visible after Esc attempts; screen:\n{}",
            pty.screen_text()
        );
    }
    Ok(())
}

pub async fn exit_tui(pty: &PtySessionHandle) -> anyhow::Result<()> {
    for _ in 0..6 {
        if pty.has_exited() {
            return Ok(());
        }
        pty.write(CTRL_C)?;
        for _ in 0..10 {
            settle(50).await;
            if pty.has_exited() {
                return Ok(());
            }
        }
    }
    Ok(())
}

pub async fn add_harness_command(
    pty: &PtySessionHandle,
    command: &str,
    expected_id: &str,
) -> anyhow::Result<()> {
    pty.write(ENTER)?;
    wait_screen(pty, "Command", 3).await?;
    pty.write_str(command)?;
    settle(300).await;
    for _ in 0..5 {
        pty.write(DOWN)?;
        settle(100).await;
    }
    pty.write(ENTER)?;
    wait_screen(pty, &format!("Saved '{expected_id}'"), 10).await?;
    Ok(())
}

pub fn mouse_move(col: u16, row: u16) -> Vec<u8> {
    format!("\x1b[<35;{col};{row}M").into_bytes()
}

pub fn mouse_click(col: u16, row: u16) -> Vec<u8> {
    format!("\x1b[<0;{col};{row}M\x1b[<0;{col};{row}m").into_bytes()
}

pub fn mouse_drag(start_col: u16, end_col: u16, row: u16) -> Vec<u8> {
    mouse_drag_rows(start_col, row, end_col, row)
}

pub fn mouse_drag_rows(start_col: u16, start_row: u16, end_col: u16, end_row: u16) -> Vec<u8> {
    format!(
        "\x1b[<0;{start_col};{start_row}M\x1b[<32;{end_col};{end_row}M\x1b[<0;{end_col};{end_row}m"
    )
    .into_bytes()
}

pub fn plain_output(pty: &PtySessionHandle) -> String {
    plain_text(&pty.captured_output())
}

pub fn plain_text(bytes: &[u8]) -> String {
    strip_csi(&String::from_utf8_lossy(bytes))
}

fn strip_csi(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut output = String::with_capacity(text.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == 0x1b && bytes.get(index + 1) == Some(&b'[') {
            let mut cursor = index + 2;
            while cursor < bytes.len() && matches!(bytes[cursor], b'0'..=b'9' | b';' | b'?') {
                cursor += 1;
            }
            if cursor < bytes.len() && bytes[cursor].is_ascii_alphabetic() {
                index = cursor + 1;
                continue;
            }
        }
        let ch = text[index..].chars().next().unwrap_or('\u{fffd}');
        output.push(ch);
        index += ch.len_utf8().max(1);
    }
    output
}

pub struct StaticHttpServer {
    pub url: String,
    task: tokio::task::JoinHandle<()>,
}

impl StaticHttpServer {
    pub async fn start(routes: Vec<(String, Vec<u8>)>) -> anyhow::Result<Self> {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let port = listener.local_addr()?.port();
        let bodies: Arc<HashMap<String, Vec<u8>>> = Arc::new(routes.into_iter().collect());
        let task = tokio::spawn(async move {
            loop {
                let accepted = listener.accept().await;
                let Ok((mut stream, _)) = accepted else {
                    return;
                };
                let bodies = Arc::clone(&bodies);
                tokio::spawn(async move {
                    let mut head = Vec::new();
                    let mut byte = [0u8; 1];
                    let read_head = async {
                        while !head.ends_with(b"\r\n\r\n") && head.len() < 64 * 1024 {
                            match stream.read(&mut byte).await {
                                Ok(0) => break,
                                Ok(_) => head.push(byte[0]),
                                Err(_) => break,
                            }
                        }
                    };
                    if tokio::time::timeout(Duration::from_secs(5), read_head)
                        .await
                        .is_err()
                    {
                        return;
                    }
                    let request_line = head
                        .split(|b| *b == b'\n')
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
                    let response = match bodies.get(&path) {
                        Some(body) => {
                            let mut response = format!(
                                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                                body.len()
                            )
                            .into_bytes();
                            response.extend_from_slice(body);
                            response
                        }
                        None => b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                            .to_vec(),
                    };
                    let _ = stream.write_all(&response).await;
                    let _ = stream.shutdown().await;
                });
            }
        });
        Ok(Self {
            url: format!("http://127.0.0.1:{port}"),
            task,
        })
    }
}

impl Drop for StaticHttpServer {
    fn drop(&mut self) {
        self.task.abort();
    }
}

pub fn sha256_hex(data: &[u8]) -> String {
    format!("{:x}", sha2::Sha256::digest(data))
}

pub fn create_tar_gz(archive: &Path, staging_dir: &Path, entry: &str) -> anyhow::Result<()> {
    let output = std::fs::File::create(archive)?;
    let encoder = flate2::write::GzEncoder::new(output, flate2::Compression::default());
    let mut builder = tar::Builder::new(encoder);
    builder.append_path_with_name(staging_dir.join(entry), entry)?;
    let encoder = builder.into_inner()?;
    encoder.finish()?;
    Ok(())
}
