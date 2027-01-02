use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::pty::PtySessionHandle;
use crate::waiting::{LONGEST_WAIT, at_least_the_longest_wait};
use sha2::Digest;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

pub const ESC: &[u8] = b"\x1b[27u";
pub const ENTER: &[u8] = b"\r";
pub const CTRL_C: &[u8] = b"\x03";
pub const TAB: &[u8] = b"\t";
pub const SHIFT_TAB: &[u8] = b"\x1b[Z";
pub const UP: &[u8] = b"\x1b[A";
pub const DOWN: &[u8] = b"\x1b[B";
pub const HOME: &[u8] = b"\x1b[H";
pub const END: &[u8] = b"\x1b[F";
pub const RIGHT: &[u8] = b"\x1b[C";
pub const LEFT: &[u8] = b"\x1b[D";
const COMPOSER_BETWEEN_TURNS: &str = "Type a message · / commands · @ files";
const EXIT_HINT: &str = "Ctrl+C again to exit";
const EFFECTS_OF_CTRL_C: [&str; 4] = [EXIT_HINT, "Message cleared", "cancelling", "Cancelled: "];
const A_CLOSING_KEY_WAS_IGNORED_AFTER: Duration = Duration::from_secs(10);
const ANOTHER_KEY_WAS_IGNORED_AFTER: Duration = Duration::from_secs(2);
const AN_EFFECT_FOLLOWS_A_CHANGE_WITHIN: Duration = Duration::from_secs(1);
const A_PAGE_KEY_WAS_IGNORED_AFTER: Duration = Duration::from_millis(500);
const BETWEEN_TWO_TYPED_LETTERS: Duration = Duration::from_millis(10);
const BETWEEN_TWO_REPEATS_OF_A_HELD_KEY: Duration = Duration::from_millis(40);
const BETWEEN_TWO_LOOKS: Duration = Duration::from_millis(5);
const ENTER_FULL_SCREEN: &str = "\x1b[?1049h";
const LEAVE_FULL_SCREEN: &str = "\x1b[?1049l";

pub async fn settle(millis: u64) {
    tokio::time::sleep(Duration::from_millis(millis)).await;
}

pub fn focused_row_text(screen: &str, label: &str) -> Option<String> {
    screen
        .lines()
        .find(|line| line.contains('▸') && line.contains(label))
        .map(str::to_owned)
}

fn marked_rows(screen: &str) -> Vec<String> {
    screen
        .lines()
        .filter(|line| line.contains('▸'))
        .map(str::to_owned)
        .collect()
}

pub async fn wait_until_screen(
    pty: &PtySessionHandle,
    awaited: &str,
    holds: impl Fn(&str) -> bool,
) -> anyhow::Result<String> {
    pty.wait_until_screen(awaited, holds).await
}

pub async fn press_and_wait_until(
    pty: &PtySessionHandle,
    keys: &[u8],
    awaited: &str,
    holds: impl Fn(&str) -> bool,
) -> anyhow::Result<String> {
    anyhow::ensure!(
        !holds(&pty.screen_text()),
        "{awaited} was there before {:?} was pressed\n{}",
        String::from_utf8_lossy(keys),
        pty.diagnostic_report()
    );
    pty.write(keys)?;
    pty.wait_until_screen(awaited, holds).await
}

pub async fn press_and_wait_for_text(
    pty: &PtySessionHandle,
    keys: &[u8],
    text: &str,
) -> anyhow::Result<String> {
    press_and_wait_until(pty, keys, &format!("screen text {text:?}"), |screen| {
        screen.contains(text)
    })
    .await
}

pub async fn press_and_wait_until_gone(
    pty: &PtySessionHandle,
    keys: &[u8],
    text: &str,
) -> anyhow::Result<String> {
    press_and_wait_until(pty, keys, &format!("a screen without {text:?}"), |screen| {
        !screen.contains(text)
    })
    .await
}

pub async fn press_and_wait_for_marked_row(
    pty: &PtySessionHandle,
    key: &[u8],
) -> anyhow::Result<()> {
    let before = marked_rows(&pty.screen_text());
    press_and_wait_until(pty, key, "another marked row", |screen| {
        let now = marked_rows(screen);
        now != before && now.len() >= before.len()
    })
    .await?;
    Ok(())
}

pub async fn turn_pages_until_shown(
    pty: &PtySessionHandle,
    page_key: &[u8],
    text: &str,
) -> anyhow::Result<String> {
    let deadline = Instant::now() + LONGEST_WAIT;
    loop {
        let before = pty.screen_text();
        if before.contains(text) {
            return Ok(before);
        }
        anyhow::ensure!(
            Instant::now() < deadline,
            "turning pages never showed {text:?}\n{}",
            pty.diagnostic_report()
        );
        pty.write(page_key)?;
        let _ = pty
            .wait_until_screen_within(A_PAGE_KEY_WAS_IGNORED_AFTER, "another page", |screen| {
                screen != before
            })
            .await;
    }
}

pub async fn wait_for_marked_row(pty: &PtySessionHandle, label: &str) -> anyhow::Result<String> {
    let screen = pty
        .wait_until_screen(&format!("a marked row with {label:?}"), |screen| {
            focused_row_text(screen, label).is_some()
        })
        .await?;
    Ok(focused_row_text(&screen, label).unwrap_or_default())
}

pub async fn prove_absent_once_shown(
    pty: &PtySessionHandle,
    absent: &[&str],
    shown_later: &str,
) -> anyhow::Result<String> {
    let screen = pty
        .wait_until_screen(&format!("screen text {shown_later:?}"), |screen| {
            screen.contains(shown_later)
        })
        .await?;
    for text in absent {
        anyhow::ensure!(
            !screen.contains(text),
            "unexpected {text:?} on screen together with {shown_later:?}\n{}",
            pty.diagnostic_report()
        );
    }
    Ok(screen)
}

fn composer_shows(screen: &str, text: &str) -> bool {
    let row = format!("▸ {}", text.trim_end());
    screen.lines().any(|line| line.starts_with(&row))
}

pub async fn wait_for_composer_text(pty: &PtySessionHandle, text: &str) -> anyhow::Result<String> {
    pty.wait_until_screen(&format!("{text:?} in the composer"), |screen| {
        composer_shows(screen, text)
    })
    .await
}

pub async fn type_into_composer(pty: &PtySessionHandle, text: &str) -> anyhow::Result<String> {
    pty.write_str(text)?;
    wait_for_composer_text(pty, text).await
}

pub async fn type_letter_by_letter(pty: &PtySessionHandle, text: &str) -> anyhow::Result<()> {
    for letter in text.chars() {
        pty.write_str(&letter.to_string())?;
        tokio::time::sleep(BETWEEN_TWO_TYPED_LETTERS).await;
    }
    Ok(())
}

pub async fn clear_composer(pty: &PtySessionHandle, typed: &str) -> anyhow::Result<()> {
    let keys = b"\x7f".repeat(typed.chars().count());
    let awaited = format!("a composer without {typed:?}");
    press_and_wait_until(pty, &keys, &awaited, |screen| {
        !composer_shows(screen, typed)
    })
    .await?;
    Ok(())
}

pub async fn send_and_wait_for_the_end(
    pty: &PtySessionHandle,
    message: &str,
    answer: &str,
) -> anyhow::Result<String> {
    let keys = format!("{message}\r");
    let awaited = format!("the answer {answer:?} and the end of the turn");
    press_and_wait_until(pty, keys.as_bytes(), &awaited, |screen| {
        screen.contains(answer) && screen.contains(COMPOSER_BETWEEN_TURNS)
    })
    .await
}

pub async fn open_every_gate(listener: TcpListener) -> anyhow::Result<()> {
    loop {
        let (mut gate, _) = listener.accept().await?;
        gate.write_u8(1).await?;
    }
}

pub async fn focus_row_down(
    pty: &PtySessionHandle,
    label: &str,
    max_steps: usize,
) -> anyhow::Result<String> {
    focus_row_with(pty, DOWN, label, max_steps).await
}

pub async fn focus_row_with(
    pty: &PtySessionHandle,
    key: &[u8],
    label: &str,
    max_steps: usize,
) -> anyhow::Result<String> {
    for _ in 0..max_steps {
        if let Some(row) = focused_row_text(&pty.screen_text(), label) {
            return Ok(row);
        }
        press_and_wait_for_marked_row(pty, key).await?;
    }
    if let Some(row) = focused_row_text(&pty.screen_text(), label) {
        return Ok(row);
    }
    anyhow::bail!(
        "row {label:?} did not receive focus after {max_steps} steps\n{}",
        pty.diagnostic_report()
    )
}

pub async fn type_bridge_token(
    pty: &PtySessionHandle,
    host: &str,
    token: &str,
) -> anyhow::Result<()> {
    wait_screen(pty, "Use a token", 8).await?;
    for key in [DOWN, DOWN, DOWN, RIGHT, ENTER] {
        pty.write(key)?;
    }
    wait_screen(pty, "Use a password", 8).await?;
    pty.write_str(host)?;
    pty.write(DOWN)?;
    pty.write_str(token)?;
    pty.write(DOWN)?;
    pty.write(ENTER)
}

pub async fn wait_screen(
    pty: &PtySessionHandle,
    needle: &str,
    timeout_secs: u64,
) -> anyhow::Result<()> {
    pty.wait_for_text(needle, timeout_secs).await
}

pub async fn hold_key_until_seen_repeatedly(
    pty: &PtySessionHandle,
    key: &[u8],
    needle: &str,
) -> anyhow::Result<()> {
    const REPEATS_WHILE_SEEN: usize = 12;
    let deadline = Instant::now() + LONGEST_WAIT;
    let mut seen = 0;
    while seen < REPEATS_WHILE_SEEN {
        anyhow::ensure!(
            Instant::now() < deadline,
            "{needle:?} did not stay on the screen while a key was held\n{}",
            pty.diagnostic_report()
        );
        pty.write(key)?;
        tokio::time::sleep(BETWEEN_TWO_REPEATS_OF_A_HELD_KEY).await;
        seen += usize::from(pty.screen_text().contains(needle));
    }
    Ok(())
}

pub async fn wait_screen_clear(
    pty: &PtySessionHandle,
    markers: &[&str],
    timeout_secs: u64,
) -> anyhow::Result<()> {
    let longest = at_least_the_longest_wait(timeout_secs);
    let awaited = format!("a screen without {markers:?}");
    pty.wait_until_screen_within(longest, &awaited, |screen| {
        markers.iter().all(|marker| !screen.contains(marker))
    })
    .await?;
    Ok(())
}

pub const END_OF_INPUT: &[u8] = if cfg!(windows) { b"\x1a" } else { b"\x04" };

pub fn assert_screen(pty: &PtySessionHandle, needle: &str) {
    let screen = pty.screen_text();
    assert!(
        screen.contains(needle),
        "missing {needle:?} on screen\n{}",
        pty.diagnostic_report()
    );
}

pub fn assert_screen_absent(pty: &PtySessionHandle, needle: &str) {
    let screen = pty.screen_text();
    assert!(
        !screen.contains(needle),
        "unexpected {needle:?} on screen\n{}",
        pty.diagnostic_report()
    );
}

pub async fn close_overlay_with_esc(pty: &PtySessionHandle, marker: &str) -> anyhow::Result<()> {
    press_and_wait_until_gone(pty, ESC, marker).await?;
    Ok(())
}

pub async fn exit_tui(pty: &PtySessionHandle) -> anyhow::Result<()> {
    let deadline = Instant::now() + LONGEST_WAIT;
    while !is_closing(pty) {
        anyhow::ensure!(
            Instant::now() < deadline,
            "Ctrl+C does not end the app\n{}",
            pty.diagnostic_report()
        );
        press_ctrl_c(pty).await?;
    }
    Ok(())
}

async fn press_ctrl_c(pty: &PtySessionHandle) -> anyhow::Result<()> {
    let before = pty.screen_text();
    let may_close_now = before.contains(EXIT_HINT);
    pty.write(CTRL_C)?;
    let mut ignored_at = Instant::now()
        + if may_close_now {
            A_CLOSING_KEY_WAS_IGNORED_AFTER
        } else {
            ANOTHER_KEY_WAS_IGNORED_AFTER
        };
    while Instant::now() < ignored_at && !is_closing(pty) {
        let screen = pty.screen_text();
        let is_new = |effect: &&str| screen.contains(*effect) && !before.contains(*effect);
        if EFFECTS_OF_CTRL_C.iter().any(is_new) {
            break;
        }
        if without_clocks_and_spinners(&screen) != without_clocks_and_spinners(&before) {
            ignored_at = ignored_at.min(Instant::now() + AN_EFFECT_FOLLOWS_A_CHANGE_WITHIN);
        }
        tokio::time::sleep(BETWEEN_TWO_LOOKS).await;
    }
    Ok(())
}

fn without_clocks_and_spinners(screen: &str) -> String {
    screen
        .chars()
        .filter(|character| {
            !character.is_ascii_digit() && !('\u{2800}'..='\u{28ff}').contains(character)
        })
        .collect()
}

fn is_closing(pty: &PtySessionHandle) -> bool {
    let output = String::from_utf8_lossy(&pty.captured_output()).into_owned();
    pty.has_exited() || output.rfind(LEAVE_FULL_SCREEN) > output.rfind(ENTER_FULL_SCREEN)
}

pub async fn add_harness_command(
    pty: &PtySessionHandle,
    command: &str,
    expected_id: &str,
) -> anyhow::Result<()> {
    pty.write(ENTER)?;
    wait_screen(pty, "Command", 3).await?;
    pty.write_str(command)?;
    submit_add_harness_form(pty).await?;
    wait_screen(pty, &format!("Saved {expected_id}"), 10).await?;
    Ok(())
}

pub async fn submit_add_harness_form(pty: &PtySessionHandle) -> anyhow::Result<()> {
    pty.write(&DOWN.repeat(7))?;
    wait_screen(pty, "Enter add", 3).await?;
    pty.write(ENTER)?;
    Ok(())
}

pub fn mouse_move(col: u16, row: u16) -> Vec<u8> {
    format!("\x1b[<35;{col};{row}M").into_bytes()
}

pub fn mouse_click(col: u16, row: u16) -> Vec<u8> {
    format!("\x1b[<0;{col};{row}M\x1b[<0;{col};{row}m").into_bytes()
}

pub fn click_text(pty: &PtySessionHandle, needle: &str) -> anyhow::Result<()> {
    let (row, line) = row_with(pty, needle)?;
    let before = line.split(needle).next().unwrap_or_default();
    click_cell(pty, before.chars().count(), row)
}

pub fn click_right_of(pty: &PtySessionHandle, needle: &str) -> anyhow::Result<()> {
    let (row, line) = row_with(pty, needle)?;
    click_cell(pty, line.trim_end().chars().count() + 1, row)
}

fn click_cell(pty: &PtySessionHandle, column: usize, row: usize) -> anyhow::Result<()> {
    pty.write(&mouse_click(
        u16::try_from(column + 1)?,
        u16::try_from(row + 1)?,
    ))
}

fn row_with(pty: &PtySessionHandle, needle: &str) -> anyhow::Result<(usize, String)> {
    let screen = pty.screen_text();
    let found = screen
        .lines()
        .enumerate()
        .find(|(_, line)| line.contains(needle));
    found
        .map(|(row, line)| (row, line.to_owned()))
        .ok_or_else(|| {
            anyhow::anyhow!(
                "nothing to click for {needle:?}\n{}",
                pty.diagnostic_report()
            )
        })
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
        if bytes.get(index) == Some(&0x1b) && bytes.get(index + 1) == Some(&b'[') {
            let mut cursor = index + 2;
            while bytes
                .get(cursor)
                .is_some_and(|byte| matches!(byte, b'0'..=b'9' | b';' | b'?'))
            {
                cursor += 1;
            }
            if bytes.get(cursor).is_some_and(u8::is_ascii_alphabetic) {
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
        let listener = TcpListener::bind("127.0.0.1:0").await?;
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
                        .map_or_default(|line| String::from_utf8_lossy(line).into_owned());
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
