use std::sync::{Arc, Mutex};

use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::sync::Notify;

#[derive(Debug, Clone)]
pub struct CapturedMail {
    pub from: String,
    pub recipients: Vec<String>,
    pub data: String,
}

impl CapturedMail {
    pub fn contains(&self, needle: &str) -> bool {
        self.data.contains(needle)
    }

    pub fn extract_code(&self, length: usize) -> Option<String> {
        let bytes = self.data.as_bytes();
        for window_start in 0..bytes.len() {
            let end = window_start + length;
            if end > bytes.len() {
                break;
            }
            let Some(window) = bytes.get(window_start..end) else {
                break;
            };
            if window.iter().all(|byte| byte.is_ascii_digit()) {
                let preceded =
                    window_start > 0 && bytes.get(window_start - 1).is_some_and(u8::is_ascii_digit);
                let followed = bytes.get(end).is_some_and(u8::is_ascii_digit);
                if !preceded && !followed {
                    return Some(String::from_utf8_lossy(window).into_owned());
                }
            }
        }
        None
    }
}

#[derive(Clone)]
pub struct MailLog {
    inner: Arc<Mutex<Vec<CapturedMail>>>,
    notify: Arc<Notify>,
}

impl Default for MailLog {
    fn default() -> Self {
        Self::new()
    }
}

impl MailLog {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(Mutex::new(Vec::new())),
            notify: Arc::new(Notify::new()),
        }
    }

    pub fn push(&self, mail: CapturedMail) {
        self.inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push(mail);
        self.notify.notify_waiters();
    }

    pub fn all(&self) -> Vec<CapturedMail> {
        self.inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    pub async fn wait_for_count(
        &self,
        count: usize,
        timeout_secs: u64,
    ) -> anyhow::Result<Vec<CapturedMail>> {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(timeout_secs);
        loop {
            let current = self.all();
            if current.len() >= count {
                return Ok(current);
            }
            let remaining = deadline.saturating_duration_since(std::time::Instant::now());
            if remaining.is_zero() {
                anyhow::bail!(
                    "timed out waiting for {count} captured mails (got {})",
                    current.len()
                );
            }
            if tokio::time::timeout(remaining, self.notify.notified())
                .await
                .is_err()
            {
                anyhow::bail!("timed out waiting for {count} captured mails");
            }
        }
    }
}

pub struct MockSmtp {
    pub host: String,
    pub port: u16,
    pub log: MailLog,
    task: tokio::task::JoinHandle<()>,
}

impl MockSmtp {
    pub async fn start() -> anyhow::Result<Self> {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let port = listener.local_addr()?.port();
        let log = MailLog::new();
        let log_task = log.clone();
        let task = tokio::spawn(async move {
            loop {
                match listener.accept().await {
                    Ok((stream, _)) => {
                        let log = log_task.clone();
                        tokio::spawn(async move {
                            let _ = handle_connection(stream, log).await;
                        });
                    }
                    Err(_) => return,
                }
            }
        });
        Ok(Self {
            host: "127.0.0.1".into(),
            port,
            log,
            task,
        })
    }

    pub fn url(&self) -> String {
        format!("smtp://{}:{}", self.host, self.port)
    }

    pub fn abort(&self) {
        self.task.abort();
    }
}

impl Drop for MockSmtp {
    fn drop(&mut self) {
        self.task.abort();
    }
}

async fn handle_connection(stream: tokio::net::TcpStream, log: MailLog) -> anyhow::Result<()> {
    let (read, mut write) = stream.into_split();
    let mut reader = BufReader::new(read);
    write.write_all(b"220 mock-smtp ready\r\n").await?;
    let mut mail_from = String::new();
    let mut recipients = Vec::new();
    let mut line = String::new();
    loop {
        line.clear();
        let read = reader.read_line(&mut line).await?;
        if read == 0 {
            return Ok(());
        }
        let command = line.trim_end();
        let upper = command.to_ascii_uppercase();
        if upper.starts_with("EHLO") || upper.starts_with("HELO") {
            write
                .write_all(b"250-mock-smtp greets you\r\n250 8BITMIME\r\n")
                .await?;
        } else if upper.starts_with("MAIL FROM:") {
            mail_from = command[10..]
                .trim()
                .trim_matches(|c| c == '<' || c == '>')
                .to_owned();
            write.write_all(b"250 OK\r\n").await?;
        } else if upper.starts_with("RCPT TO:") {
            recipients.push(
                command[8..]
                    .trim()
                    .trim_matches(|c| c == '<' || c == '>')
                    .to_owned(),
            );
            write.write_all(b"250 OK\r\n").await?;
        } else if upper == "DATA" {
            write
                .write_all(b"354 End data with <CR><LF>.<CR><LF>\r\n")
                .await?;
            let mut data = String::new();
            loop {
                line.clear();
                let read = reader.read_line(&mut line).await?;
                if read == 0 {
                    return Ok(());
                }
                if line.trim_end() == "." {
                    break;
                }
                data.push_str(&line);
            }
            log.push(CapturedMail {
                from: mail_from.clone(),
                recipients: recipients.clone(),
                data,
            });
            write.write_all(b"250 OK\r\n").await?;
        } else if upper == "RSET" {
            mail_from.clear();
            recipients.clear();
            write.write_all(b"250 OK\r\n").await?;
        } else if upper == "NOOP" {
            write.write_all(b"250 OK\r\n").await?;
        } else if upper == "QUIT" {
            write.write_all(b"221 Bye\r\n").await?;
            return Ok(());
        } else {
            write.write_all(b"502 command not implemented\r\n").await?;
        }
    }
}
