use std::collections::BTreeMap;
use std::path::Path;

use crate::local_events::LocalEventStore;
use crate::model_effort::restore_remembered_thought_level;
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
        store: &LocalEventStore,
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
        let requested_model = harness.effective_model(model_id).map(str::to_owned);
        if let Some(model_id) = requested_model.as_deref()
            && let Err(error) = native.set_model(model_id).await
        {
            native.shutdown().await;
            return Err(error);
        }
        restore_remembered_thought_level(
            &mut native,
            store,
            harness_id,
            requested_model.as_deref(),
        )
        .await;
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
