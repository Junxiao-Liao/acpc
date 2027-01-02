use std::collections::BTreeMap;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use acpc_protocol::capabilities::{HarnessLoginConfig, HarnessLoginStatus};
use anyhow::{anyhow, ensure};
use rust_i18n::t;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{ChildStdin, Command};
use tokio::sync::{mpsc, watch};
use tokio::time::timeout;
use tokio_util::sync::CancellationToken;

use crate::diagnostics::mask_secret_values;
use crate::strings::harness_login::{
    LOGIN_CANCELLED, LOGIN_COMMAND_EMPTY, LOGIN_COMPLETED, LOGIN_EXITED_WITH_ERROR,
    LOGIN_EXITED_WITH_LINE, LOGIN_PROCESS_FAILED, LOGIN_PROCESS_START_FAILED,
};
use crate::transport::installed_programs::program_to_start;

const OUTPUT_AFTER_EXIT: Duration = Duration::from_millis(200);
const MAX_LINE_BYTES: usize = 8 * 1024;

#[derive(Clone)]
pub struct HarnessLoginAttempt {
    status: watch::Receiver<HarnessLoginStatus>,
    answers: mpsc::Sender<String>,
    cancel: CancellationToken,
}

#[derive(Default)]
struct SeenOutput {
    url: Option<String>,
    code: Option<String>,
    last_line: Option<String>,
}

impl SeenOutput {
    fn failure(self) -> HarnessLoginStatus {
        HarnessLoginStatus::Failed {
            message: match self.last_line {
                Some(line) => t!(LOGIN_EXITED_WITH_LINE, line = line).into_owned(),
                None => t!(LOGIN_EXITED_WITH_ERROR).into_owned(),
            },
        }
    }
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
        let mut command = Command::new(program_to_start(
            &config.command,
            env.get("PATH").map(String::as_str),
            Path::new("."),
        ));
        command.args(&config.args).envs(env);
        Self::run(command, Stdio::null())
    }

    pub fn run(mut command: Command, answers_to: Stdio) -> anyhow::Result<Self> {
        command
            .stdin(answers_to)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        let mut child = command
            .spawn()
            .map_err(|_| anyhow!(t!(LOGIN_PROCESS_START_FAILED).to_string()))?;
        let stdout = child.stdout.take();
        let stderr = child.stderr.take();
        let mut stdin = child.stdin.take();
        let (task_status, status) = watch::channel(HarnessLoginStatus::Pending);
        let (answers, mut given) = mpsc::channel::<String>(1);
        let cancel = CancellationToken::new();
        let task_cancel = cancel.clone();
        tokio::spawn(async move {
            let mut stdout_reader = stdout.map(|pipe| BufReader::new(pipe).lines());
            let mut stderr_reader = stderr.map(|pipe| BufReader::new(pipe).lines());
            let mut seen = SeenOutput::default();
            let final_status = loop {
                tokio::select! {
                    _ = task_cancel.cancelled() => {
                        let _ = child.kill().await;
                        break HarnessLoginStatus::Failed {
                            message: t!(LOGIN_CANCELLED).to_string(),
                        };
                    }
                    Some(answer) = given.recv(), if stdin.is_some() => {
                        if write_answer(stdin.as_mut(), &answer).await.is_err() {
                            stdin = None;
                        }
                    }
                    line = next_line(&mut stdout_reader), if stdout_reader.is_some() => {
                        match line {
                            Some(text) => {
                                observe_login_line(&text, &mut seen, &task_status);
                            }
                            None => stdout_reader = None,
                        }
                    }
                    line = next_line(&mut stderr_reader), if stderr_reader.is_some() => {
                        match line {
                            Some(text) => {
                                observe_login_line(&text, &mut seen, &task_status);
                            }
                            None => stderr_reader = None,
                        }
                    }
                    exit = child.wait() => {
                        break match exit {
                            Ok(code) if code.success() => HarnessLoginStatus::Succeeded {
                                message: t!(LOGIN_COMPLETED).to_string(),
                            },
                            Ok(_) => {
                                while let Some(text) = line_after_exit(&mut stdout_reader).await {
                                    observe_login_line(&text, &mut seen, &task_status);
                                }
                                while let Some(text) = line_after_exit(&mut stderr_reader).await {
                                    observe_login_line(&text, &mut seen, &task_status);
                                }
                                seen.failure()
                            }
                            Err(_) => HarnessLoginStatus::Failed {
                                message: t!(LOGIN_PROCESS_FAILED).to_string(),
                            },
                        };
                    }
                }
            };
            task_status.send_replace(final_status);
        });
        Ok(Self {
            status,
            answers,
            cancel,
        })
    }

    pub fn status(&self) -> HarnessLoginStatus {
        self.status.borrow().clone()
    }

    pub fn watch(&self) -> watch::Receiver<HarnessLoginStatus> {
        self.status.clone()
    }

    pub fn answer(&self, text: String) {
        drop(self.answers.try_send(text));
    }

    pub fn cancel(&self) {
        self.cancel.cancel();
    }
}

async fn write_answer(stdin: Option<&mut ChildStdin>, answer: &str) -> std::io::Result<()> {
    if let Some(stdin) = stdin {
        stdin.write_all(format!("{answer}\n").as_bytes()).await?;
        stdin.flush().await?;
    }
    Ok(())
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

async fn line_after_exit<R: tokio::io::AsyncRead + Unpin>(
    reader: &mut Option<tokio::io::Lines<BufReader<R>>>,
) -> Option<String> {
    timeout(OUTPUT_AFTER_EXIT, next_line(reader)).await.ok()?
}

fn observe_login_line(
    raw: &str,
    seen: &mut SeenOutput,
    status: &watch::Sender<HarnessLoginStatus>,
) {
    let clean = mask_secret_values(&sanitize_line(raw));
    if clean.is_empty() {
        return;
    }
    if let Some(url) = extract_https_url(&clean) {
        seen.url = Some(url);
    }
    if let Some(code) = extract_device_code(&clean) {
        seen.code = Some(code);
    }
    seen.last_line = Some(clean.clone());
    if seen.url.is_some() || seen.code.is_some() {
        status.send_replace(HarnessLoginStatus::AwaitingUser {
            url: seen.url.clone(),
            code: seen.code.clone(),
            message: clean,
        });
    }
}

fn sanitize_line(raw: &str) -> String {
    let mut out = String::new();
    for ch in raw.chars() {
        if !ch.is_control() {
            if out.len() + ch.len_utf8() > MAX_LINE_BYTES {
                out.push('…');
                break;
            }
            out.push(ch);
        }
    }
    out.trim().to_owned()
}

fn extract_https_url(line: &str) -> Option<String> {
    for token in line.split_whitespace() {
        let trimmed = token
            .trim_matches(|ch: char| matches!(ch, '"' | '\'' | '(' | ')' | '<' | '>' | ',' | '.'));
        if trimmed.starts_with("https://") && trimmed.len() > "https://".len() {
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
