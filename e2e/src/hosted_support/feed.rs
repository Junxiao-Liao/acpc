use crate::failure_details::{show_bytes};
use std::time::Duration;

use anyhow::{Context, bail, ensure};
use reqwest::Response;
use tokio::time::timeout;

const READ_DEADLINE: Duration = Duration::from_secs(40);

pub struct EventFeed {
    response: Response,
    buffer: Vec<u8>,
}

impl EventFeed {
    pub fn new(response: Response) -> Self {
        Self {
            response,
            buffer: Vec::new(),
        }
    }

    pub async fn expect_event(&mut self, event: &str, data: &str) -> anyhow::Result<()> {
        let event_line = self.read_line().await?;
        ensure!(
            event_line == format!("event: {event}"),
            "unexpected event line {event_line:?}"
        );
        let data_line = self.read_line().await?;
        ensure!(
            data_line == format!("data: {data}"),
            "unexpected data line {data_line:?}"
        );
        let blank = self.read_line().await?;
        ensure!(blank.is_empty(), "missing event terminator {blank:?}");
        Ok(())
    }

    pub async fn expect_idle(&mut self, window: Duration) -> anyhow::Result<()> {
        ensure!(
            self.buffer.is_empty(),
            "stream has unconsumed buffered bytes"
        );
        match timeout(window, self.response.chunk()).await {
            Err(_) => Ok(()),
            Ok(Ok(None)) => bail!("stream closed while expecting silence"),
            Ok(Ok(Some(chunk))) => bail!("unexpected stream bytes: {chunk:?}"),
            Ok(Err(error)) => Err(error.into()),
        }
    }

    pub async fn expect_closed(&mut self) -> anyhow::Result<()> {
        ensure!(
            self.buffer.is_empty(),
            "stream has unconsumed buffered bytes"
        );
        timeout(READ_DEADLINE, async {
            match self.response.chunk().await? {
                Some(chunk) => bail!("stream produced bytes instead of closing: {chunk:?}"),
                None => Ok(()),
            }
        })
        .await
        .context("stream did not close before deadline")?
    }

    async fn read_line(&mut self) -> anyhow::Result<String> {
        timeout(READ_DEADLINE, self.read_line_inner())
            .await
            .context("timed out waiting for stream line")?
    }

    async fn read_line_inner(&mut self) -> anyhow::Result<String> {
        loop {
            if let Some(position) = self.buffer.iter().position(|byte| *byte == b'\n') {
                let mut bytes: Vec<u8> = self.buffer.drain(..=position).collect();
                bytes.pop();
                return String::from_utf8(bytes).context("stream line is not UTF-8");
            }
            let chunk = self
                .response
                .chunk()
                .await?
                .context("stream ended before a complete line")?;
            show_bytes("stream received", &chunk);
            self.buffer.extend_from_slice(&chunk);
        }
    }
}
