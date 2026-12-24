use std::collections::BTreeMap;
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use acpc_protocol::capabilities::{HarnessLoginConfig, HarnessLoginStatus};
use anyhow::{anyhow, ensure};
use rust_i18n::t;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;
use tokio::sync::RwLock;
use tokio::time::timeout;
use tokio_util::sync::CancellationToken;

use crate::strings::harness_login::{
    LOGIN_CANCELLED, LOGIN_COMMAND_EMPTY, LOGIN_COMPLETED, LOGIN_EXITED_WITH_ERROR,
    LOGIN_PROCESS_FAILED, LOGIN_PROCESS_START_FAILED, LOGIN_TIMED_OUT, LOGIN_WAITING,
};


const LOGIN_TIMEOUT: Duration = Duration::from_secs(300);
const MAX_LINE_BYTES: usize = 512;

#[derive(Clone)]
pub struct HarnessLoginAttempt {
    status: Arc<RwLock<HarnessLoginStatus>>,
    cancel: CancellationToken,
}

impl HarnessLoginAttempt {
    pub fn start(
        config: &HarnessLoginConfig,
        env: &BTreeMap<String, String>,
    ) -> anyhow::Result<Self> {
        ensure!(
            !config.command.trim().is_empty(),
            t!(LOGIN_COMMAND_EMPTY).to_string()
        );
        let mut command = Command::new(&config.command);
        command
            .args(&config.args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        for (name, value) in env {
            command.env(name, value);
        }
        let mut child = command
            .spawn()
            .map_err(|_| anyhow!(t!(LOGIN_PROCESS_START_FAILED).to_string()))?;
        let stdout = child.stdout.take();
        let stderr = child.stderr.take();
        let status = Arc::new(RwLock::new(HarnessLoginStatus::Pending));
        let cancel = CancellationToken::new();
        let task_status = Arc::clone(&status);
        let task_cancel = cancel.clone();
        tokio::spawn(async move {
            let mut stdout_reader = stdout.map(|pipe| BufReader::new(pipe).lines());
            let mut stderr_reader = stderr.map(|pipe| BufReader::new(pipe).lines());
            let mut seen_url = None::<String>;
            let mut seen_code = None::<String>;
            let mut last_message = t!(LOGIN_WAITING).to_string();
            let outcome = timeout(LOGIN_TIMEOUT, async {
                loop {
                    tokio::select! {
                        _ = task_cancel.cancelled() => {
                            let _ = child.kill().await;
                            return HarnessLoginStatus::Failed {
                                message: t!(LOGIN_CANCELLED).to_string(),
                            };
                        }
                        line = next_line(&mut stdout_reader), if stdout_reader.is_some() => {
                            match line {
                                Some(text) => {
                                    observe_login_line(
                                        &text,
                                        &mut seen_url,
                                        &mut seen_code,
                                        &mut last_message,
                                        &task_status,
                                    ).await;
                                }
                                None => stdout_reader = None,
                            }
                        }
                        line = next_line(&mut stderr_reader), if stderr_reader.is_some() => {
                            match line {
                                Some(text) => {
                                    observe_login_line(
                                        &text,
                                        &mut seen_url,
                                        &mut seen_code,
                                        &mut last_message,
                                        &task_status,
                                    ).await;
                                }
                                None => stderr_reader = None,
                            }
                        }
                        exit = child.wait() => {
                            return match exit {
                                Ok(code) if code.success() => HarnessLoginStatus::Succeeded {
                                    message: t!(LOGIN_COMPLETED).to_string(),
                                },
                                Ok(_) => HarnessLoginStatus::Failed {
                                    message: t!(LOGIN_EXITED_WITH_ERROR).to_string(),
                                },
                                Err(_) => HarnessLoginStatus::Failed {
                                    message: t!(LOGIN_PROCESS_FAILED).to_string(),
                                },
                            };
                        }
                    }
                }
            })
            .await;
            let final_status = match outcome {
                Ok(state) => state,
                Err(_) => {
                    let _ = child.kill().await;
                    HarnessLoginStatus::Failed {
                        message: t!(LOGIN_TIMED_OUT).to_string(),
                    }
                }
            };
            *task_status.write().await = final_status;
        });
        Ok(Self { status, cancel })
    }

    pub async fn status(&self) -> HarnessLoginStatus {
        self.status.read().await.clone()
    }

    pub fn cancel(&self) {
        self.cancel.cancel();
    }
}

async fn next_line<R: tokio::io::AsyncRead + Unpin>(
    reader: &mut Option<tokio::io::Lines<BufReader<R>>>,
) -> Option<String> {
    let lines = reader.as_mut()?;
    match lines.next_line().await {
        Ok(Some(line)) => Some(line),
        _ => None,
    }
}

async fn observe_login_line(
    raw: &str,
    seen_url: &mut Option<String>,
    seen_code: &mut Option<String>,
    last_message: &mut String,
    status: &Arc<RwLock<HarnessLoginStatus>>,
) {
    let clean = sanitize_line(raw);
    if clean.is_empty() || looks_secret(&clean) {
        return;
    }
    if let Some(url) = extract_https_url(&clean) {
        *seen_url = Some(url);
    }
    if let Some(code) = extract_device_code(&clean) {
        *seen_code = Some(code);
    }
    *last_message = clean;
    if seen_url.is_some() || seen_code.is_some() {
        *status.write().await = HarnessLoginStatus::AwaitingUser {
            url: seen_url.clone(),
            code: seen_code.clone(),
            message: last_message.clone(),
        };
    }
}

fn sanitize_line(raw: &str) -> String {
    let mut out = String::new();
    for ch in raw.chars() {
        if !ch.is_control() {
            if out.len() + ch.len_utf8() > MAX_LINE_BYTES {
                break;
            }
            out.push(ch);
        }
    }
    out.trim().to_owned()
}

fn looks_secret(line: &str) -> bool {
    let lower = line.to_ascii_lowercase();
    lower.contains("bearer ")
        || lower.contains("api_key=")
        || lower.contains("secret=")
        || lower.contains("access_token")
        || lower.contains("refresh_token")
        || lower.contains("password=")
        || lower.contains("sk-")
}

fn extract_https_url(line: &str) -> Option<String> {
    for token in line.split_whitespace() {
        let trimmed = token
            .trim_matches(|ch: char| matches!(ch, '"' | '\'' | '(' | ')' | '<' | '>' | ',' | '.'));
        if trimmed.starts_with("https://")
            && trimmed.len() > "https://".len()
            && trimmed.len() <= 300
        {
            return Some(trimmed.to_owned());
        }
    }
    None
}

fn extract_device_code(line: &str) -> Option<String> {
    let lower = line.to_ascii_lowercase();
    if let Some(index) = lower.find("code:") {
        let rest = line[index + 5..].trim();
        let token = rest.split_whitespace().next()?;
        let cleaned = token.trim_matches(|ch: char| matches!(ch, '"' | '\'' | '.' | ','));
        if !cleaned.is_empty() && cleaned.len() <= 32 {
            return Some(cleaned.to_owned());
        }
    }
    for token in line.split_whitespace() {
        let cleaned =
            token.trim_matches(|ch: char| matches!(ch, '"' | '\'' | '.' | ',' | '(' | ')'));
        if let Some((left, right)) = cleaned.split_once('-')
            && (3..=6).contains(&left.len())
            && (3..=6).contains(&right.len())
            && left
                .chars()
                .all(|ch| ch.is_ascii_uppercase() || ch.is_ascii_digit())
            && right
                .chars()
                .all(|ch| ch.is_ascii_uppercase() || ch.is_ascii_digit())
        {
            return Some(cleaned.to_owned());
        }
    }
    None
}
