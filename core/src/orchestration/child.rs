use std::collections::BTreeMap;
use std::path::Path;

use crate::registry::Registry;
use crate::{NativeConnection, Peer, Session, connect};

pub struct ChildSession {
    pub projection_id: String,
    pub native: Option<Session>,
    pub children: BTreeMap<String, ChildSession>,
    pub wire_cwd: String,
}

impl ChildSession {
    pub async fn open(
        registry: &Registry,
        local_cwd: &Path,
        harness_id: &str,
        model_id: Option<&str>,
        projection_id: String,
    ) -> anyhow::Result<Self> {
        let harness = registry.harness(harness_id)?;
        let wire_cwd = harness.wire_cwd(local_cwd)?.to_owned();
        let transport = connect(harness, local_cwd).await?;
        let mut native = NativeConnection::open(Peer::new(transport))
            .await?
            .new_session(&wire_cwd)
            .await?;
        if let Some(model_id) = model_id.map(str::trim).filter(|value| !value.is_empty())
            && let Err(error) = native.set_model(model_id).await
        {
            native.shutdown().await;
            return Err(error);
        }
        Ok(Self {
            projection_id,
            native: Some(native),
            children: BTreeMap::new(),
            wire_cwd,
        })
    }

    pub async fn shutdown(mut self) {
        let mut pending: Vec<ChildSession> =
            std::mem::take(&mut self.children).into_values().collect();
        if let Some(native) = self.native.take() {
            native.shutdown().await;
        }
        while let Some(mut child) = pending.pop() {
            pending.extend(std::mem::take(&mut child.children).into_values());
            if let Some(native) = child.native.take() {
                native.shutdown().await;
            }
        }
    }
}
