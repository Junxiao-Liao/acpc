use std::path::Path;
use std::time::Duration;

use acpc_protocol::handoff::HandoffArtifact;
use anyhow::{anyhow, ensure};
use serde_json::Value;
use tokio::time::timeout;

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
    let result = timeout(Duration::from_secs(45), async {
        let mut text = String::new();
        session
            .prompt(&prompt, async |update| -> anyhow::Result<()> {
                if let Some(part) = update
                    .get("content")
                    .and_then(|value| value.get("text"))
                    .and_then(Value::as_str)
                    .filter(|_| {
                        update.get("sessionUpdate").and_then(Value::as_str)
                            == Some("agent_message_chunk")
                    })
                {
                    text.extend(
                        part.chars()
                            .filter(|c| !c.is_control() || *c == '\n' || *c == '\t')
                            .take(2048usize.saturating_sub(text.len())),
                    );
                }
                Ok(())
            })
            .await?;
        ensure!(!text.trim().is_empty(), "handoff summary was empty");
        Ok::<String, anyhow::Error>(text)
    })
    .await;
    session.shutdown().await;
    match result {
        Ok(result) => result,
        Err(_) => Err(anyhow!("handoff summary timed out")),
    }
}
