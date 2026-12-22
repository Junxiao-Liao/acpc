#![allow(dead_code)]

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use acpc_e2e::pty::PtySessionHandle;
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
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut state: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let bit_length = (data.len() as u64) * 8;
    let mut padded = data.to_vec();
    padded.push(0x80);
    while padded.len() % 64 != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_length.to_be_bytes());
    for block in padded.as_chunks::<64>().0 {
        let mut schedule = [0u32; 64];
        for (index, word) in schedule.iter_mut().take(16).enumerate() {
            *word = u32::from_be_bytes([
                block[index * 4],
                block[index * 4 + 1],
                block[index * 4 + 2],
                block[index * 4 + 3],
            ]);
        }
        for index in 16..64 {
            let s0 = schedule[index - 15].rotate_right(7)
                ^ schedule[index - 15].rotate_right(18)
                ^ (schedule[index - 15] >> 3);
            let s1 = schedule[index - 2].rotate_right(17)
                ^ schedule[index - 2].rotate_right(19)
                ^ (schedule[index - 2] >> 10);
            schedule[index] = schedule[index - 16]
                .wrapping_add(s0)
                .wrapping_add(schedule[index - 7])
                .wrapping_add(s1);
        }
        let mut a = state[0];
        let mut b = state[1];
        let mut c = state[2];
        let mut d = state[3];
        let mut e = state[4];
        let mut f = state[5];
        let mut g = state[6];
        let mut h = state[7];
        for index in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = h
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[index])
                .wrapping_add(schedule[index]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);
            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        state[0] = state[0].wrapping_add(a);
        state[1] = state[1].wrapping_add(b);
        state[2] = state[2].wrapping_add(c);
        state[3] = state[3].wrapping_add(d);
        state[4] = state[4].wrapping_add(e);
        state[5] = state[5].wrapping_add(f);
        state[6] = state[6].wrapping_add(g);
        state[7] = state[7].wrapping_add(h);
    }
    state.iter().map(|word| format!("{word:08x}")).collect()
}

pub fn create_tar_gz(archive: &Path, staging_dir: &Path, entry: &str) -> anyhow::Result<()> {
    let output = std::process::Command::new("tar")
        .arg("-czf")
        .arg(archive)
        .arg("-C")
        .arg(staging_dir)
        .arg(entry)
        .output()?;
    anyhow::ensure!(
        output.status.success(),
        "tar failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(())
}
