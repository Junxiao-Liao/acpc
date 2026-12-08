use std::path::{Path, PathBuf};

use acpc_core::local_events::LocalEventStore;
use acpc_core::registry::{Harness, Registry};
use acpc_core::{NativeConnection, Peer, Session, SessionLease, connect, resume_logical_session};
use acpc_protocol::events::Event;
use anyhow::Context;
use uuid::Uuid;

use crate::native_session::select_session;

pub struct LaunchInput<'a> {
    pub registry: &'a Registry,
    pub store: &'a LocalEventStore,
    pub cwd: Option<&'a Path>,
    pub harness_id: Option<&'a str>,
    pub import_native: Option<&'a str>,
    pub resume: Option<Uuid>,
    pub forms: bool,
}

pub struct LaunchedSession {
    pub session_lease: SessionLease,
    pub session: Session,
    pub logical_session_id: Uuid,
    pub harness_id: String,
    pub current_is_local: bool,
    pub local_cwd: PathBuf,
}

pub async fn start(input: LaunchInput<'_>) -> anyhow::Result<LaunchedSession> {
    if let Some(logical_session_id) = input.resume {
        return resume(input, logical_session_id).await;
    }
    create(input).await
}

async fn resume(
    input: LaunchInput<'_>,
    logical_session_id: Uuid,
) -> anyhow::Result<LaunchedSession> {
    if !input.store.exists(logical_session_id).await? {
        anyhow::bail!("unknown logical session");
    }
    let session_lease = input
        .store
        .try_claim(logical_session_id)
        .await?
        .ok_or_else(|| anyhow::anyhow!("logical session is active in another client"))?;
    let binding = input.store.latest_binding(logical_session_id).await?;
    let harness = input.registry.harness(&binding.harness_id)?;
    let current_is_local = matches!(harness, Harness::Stdio { .. });
    let path = input.cwd.unwrap_or_else(|| match harness {
        Harness::Stdio { .. } => Path::new(&binding.cwd),
        Harness::Remote { .. } => Path::new("."),
    });
    let local_cwd = canonical_cwd(Some(path))?;
    let session = resume_logical_session(harness, &local_cwd, &binding, input.forms).await?;
    Ok(LaunchedSession {
        session_lease,
        session,
        logical_session_id,
        harness_id: binding.harness_id,
        current_is_local,
        local_cwd,
    })
}

async fn create(input: LaunchInput<'_>) -> anyhow::Result<LaunchedSession> {
    let harness_id = input
        .harness_id
        .ok_or_else(|| anyhow::anyhow!("harness argument is required"))?;
    let harness = input.registry.harness(harness_id)?;
    let current_is_local = matches!(harness, Harness::Stdio { .. });
    let local_cwd = canonical_cwd(input.cwd)?;
    let wire_cwd = harness.wire_cwd(&local_cwd)?.to_owned();
    let logical_session_id = Uuid::new_v4();
    let session_lease = input
        .store
        .try_claim(logical_session_id)
        .await?
        .ok_or_else(|| anyhow::anyhow!("logical session is active in another client"))?;
    let transport = connect(harness, &local_cwd).await?;
    let connection = NativeConnection::open_with_forms(Peer::new(transport), input.forms).await?;
    let (session, imported_updates) =
        select_session(connection, &wire_cwd, input.import_native).await?;
    if let Err(error) = input.store.create(logical_session_id, &wire_cwd).await {
        session.shutdown().await;
        return Err(error);
    }
    let mut events = vec![Event::HarnessBound {
        harness_id: harness_id.to_owned(),
        native_session_id: session.native_id.clone(),
        cwd: Some(wire_cwd),
    }];
    events.extend(
        imported_updates
            .into_iter()
            .map(|update| Event::AgentUpdate { update }),
    );
    if let Err(error) = input.store.append_batch(logical_session_id, events).await {
        session.shutdown().await;
        return Err(error);
    }
    Ok(LaunchedSession {
        session_lease,
        session,
        logical_session_id,
        harness_id: harness_id.to_owned(),
        current_is_local,
        local_cwd,
    })
}

pub(crate) fn canonical_cwd(cwd: Option<&Path>) -> anyhow::Result<PathBuf> {
    let cwd = cwd.unwrap_or_else(|| Path::new("."));
    std::fs::canonicalize(cwd).with_context(|| format!("failed to resolve {}", cwd.display()))
}
