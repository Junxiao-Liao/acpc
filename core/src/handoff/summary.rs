use std::future::Future;
use std::path::Path;
use std::pin::Pin;
use std::time::Duration;

use acpc_protocol::handoff::HandoffArtifact;
use anyhow::{anyhow, ensure};
use rust_i18n::t;
use serde_json::Value;
use tokio::time::timeout;

use super::strings::{SUMMARY_COLLECTOR_POISONED, SUMMARY_EMPTY, SUMMARY_TIMED_OUT};
use crate::handoff::compile::SUMMARIZE_PREFIX;
use crate::native_connection::NativeConnection;
use crate::peer::Peer;
use crate::registry::Registry;
use crate::transport::connect;

pub(crate) async fn summarize(
    registry: &Registry,
    local_cwd: &Path,
    id: &str,
    artifact: &HandoffArtifact,
) -> anyhow::Result<String> {
    let harness = registry.harness(id)?;
    let wire_cwd = harness.wire_cwd(local_cwd)?;
    let serialized = serde_json::to_string(artifact)?;
    let transport = connect(harness, local_cwd).await?;
    let connection = NativeConnection::open(Peer::new(transport)).await?;
    let mut session = connection.new_session(wire_cwd).await?;
    let prompt = format!("{}{}", SUMMARIZE_PREFIX, serialized);
    let collected = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
    let updates = std::sync::Arc::clone(&collected);
    let result = timeout(Duration::from_secs(45), async {
        {
            let response: Pin<Box<dyn Future<Output = anyhow::Result<()>> + Send + '_>> = Box::pin(
                session.prompt(&prompt, async move |update| -> anyhow::Result<()> {
                    if let Some(part) = update
                        .get("content")
                        .and_then(|value| value.get("text"))
                        .and_then(Value::as_str)
                        .filter(|_| {
                            update.get("sessionUpdate").and_then(Value::as_str)
                                == Some("agent_message_chunk")
                        })
                    {
                        let mut text = updates
                            .lock()
                            .map_err(|_| anyhow!(t!(SUMMARY_COLLECTOR_POISONED).to_string()))?;
                        let remaining = 2048usize.saturating_sub(text.len());
                        text.extend(
                            part.chars()
                                .filter(|c| !c.is_control() || *c == '\n' || *c == '\t')
                                .take(remaining),
                        );
                    }
                    Ok(())
                }),
            );
            response.await?;
        }
        let text = collected
            .lock()
            .map_err(|_| anyhow!(t!(SUMMARY_COLLECTOR_POISONED).to_string()))?
            .clone();
        ensure!(!text.trim().is_empty(), t!(SUMMARY_EMPTY).to_string());
        Ok::<String, anyhow::Error>(text)
    })
    .await;
    session.shutdown().await;
    match result {
        Ok(result) => result,
        Err(_) => Err(anyhow!(t!(SUMMARY_TIMED_OUT).to_string())),
    }
}
