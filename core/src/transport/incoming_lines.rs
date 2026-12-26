use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncRead, BufReader};
use tokio::sync::mpsc;

const LONGEST_LINE_BYTES: usize = 64 * 1024 * 1024;
const KEPT_START_BYTES: usize = 8 * 1024;
const SHOWN_START_CHARACTERS: usize = 200;
const READ_AT_ONCE_BYTES: usize = 64 * 1024;

pub enum IncomingLine {
    Message(Value),
    NoMessage { start: String },
    TooLarge { request: Option<LargeMessage> },
}

pub struct LargeMessage {
    pub id: Value,
    pub asks: bool,
}

pub(super) async fn read_lines(
    output: impl AsyncRead + Unpin,
    incoming: &mpsc::Sender<anyhow::Result<IncomingLine>>,
) {
    let mut reader = BufReader::with_capacity(READ_AT_ONCE_BYTES, output);
    while let Some(line) = next_line(&mut reader).await {
        let line = line.message();
        if let Some(line) = line
            && incoming.send(Ok(line)).await.is_err()
        {
            return;
        }
    }
}

struct RawLine {
    bytes: Vec<u8>,
    too_large: bool,
}

impl RawLine {
    fn add(&mut self, part: &[u8]) {
        if self.too_large {
            return;
        }
        if self.bytes.len() + part.len() > LONGEST_LINE_BYTES {
            self.too_large = true;
            let missing = KEPT_START_BYTES.saturating_sub(self.bytes.len());
            self.bytes.extend(part.iter().take(missing));
            self.bytes.truncate(KEPT_START_BYTES);
            self.bytes.shrink_to_fit();
            return;
        }
        self.bytes.extend_from_slice(part);
    }

    fn message(self) -> Option<IncomingLine> {
        if self.too_large {
            let start = String::from_utf8_lossy(&self.bytes);
            return Some(IncomingLine::TooLarge {
                request: large_message(&start),
            });
        }
        if self.bytes.iter().all(u8::is_ascii_whitespace) {
            return None;
        }
        Some(serde_json::from_slice(&self.bytes).map_or_else(
            |_| IncomingLine::NoMessage {
                start: start_of(&String::from_utf8_lossy(&self.bytes)),
            },
            IncomingLine::Message,
        ))
    }
}

pub(crate) fn start_of(line: &str) -> String {
    let line = line.trim();
    let shown = line
        .chars()
        .take(SHOWN_START_CHARACTERS)
        .collect::<String>();
    if shown.len() < line.len() {
        format!("{shown}…")
    } else {
        shown
    }
}

async fn next_line<Output: AsyncRead + Unpin>(reader: &mut BufReader<Output>) -> Option<RawLine> {
    let mut line = RawLine {
        bytes: Vec::new(),
        too_large: false,
    };
    loop {
        let Ok(available) = reader.fill_buf().await else {
            return None;
        };
        if available.is_empty() {
            return (!line.bytes.is_empty()).then_some(line);
        }
        let mut parts = available.splitn(2, |byte| *byte == b'\n');
        let part = parts.next().unwrap_or_default();
        let is_complete = parts.next().is_some();
        let read = part.len() + usize::from(is_complete);
        line.add(part);
        reader.consume(read);
        if is_complete {
            return Some(line);
        }
    }
}

fn large_message(start: &str) -> Option<LargeMessage> {
    let envelope_ends = ["\"params\"", "\"result\"", "\"error\""]
        .iter()
        .filter_map(|key| start.find(key))
        .min()?;
    let envelope = start.get(..envelope_ends)?.trim_end().trim_end_matches(',');
    let envelope = serde_json::from_str::<Value>(&format!("{envelope}}}")).ok()?;
    Some(LargeMessage {
        id: envelope.get("id")?.clone(),
        asks: envelope.get("method").is_some(),
    })
}
