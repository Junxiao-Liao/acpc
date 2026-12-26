use std::path::Path;

use acpc_protocol::events::Event;
use anyhow::ensure;
use rust_i18n::t;
use uuid::Uuid;

use crate::diagnostics::{LogFields, log_error};
use crate::driver_error::{DriverError, classify_driver_error};
use crate::handoff::{HandoffSource, SwitchContext, record_switch, stage_switch};
use crate::local_events::LocalEventStore;
use crate::native_connection::NativeSessionNotIdle;
use crate::orchestration::open_lead_connection;
use crate::registry::{ActiveOrchestration, Registry};
use crate::session::Session;
use crate::session_notice::session_notice;
use crate::strings::session_recovery::{IDLE_HARNESS_DISCONNECTED, WORKSPACE_BINDING_MISMATCH};

pub struct SavedSession<'a> {
    pub store: &'a LocalEventStore,
    pub registry: &'a Registry,
    pub logical_session_id: Uuid,
    pub local_cwd: &'a Path,
    pub forms: bool,
    pub orchestration: Option<ActiveOrchestration>,
}

pub fn harness_was_lost(error: &anyhow::Error) -> bool {
    matches!(
        classify_driver_error(error),
        Some(DriverError::HarnessDisconnected(_) | DriverError::HarnessCrashed(_))
    )
}

pub async fn record_harness_loss(
    store: &LocalEventStore,
    logical_session_id: Uuid,
    error: &anyhow::Error,
) -> String {
    log_error(
        "live_session",
        "idle_harness_disconnected",
        format!("idle harness disconnected: {error:#}"),
        &LogFields::new().session(logical_session_id.to_string()),
    );
    let message = t!(IDLE_HARNESS_DISCONNECTED).to_string();
    let update = session_notice(&message);
    let _ = store
        .append(logical_session_id, Event::AgentUpdate { update })
        .await;
    message
}

pub async fn reopen_saved_session(saved: SavedSession<'_>) -> anyhow::Result<Session> {
    let SavedSession {
        store,
        registry,
        logical_session_id,
        local_cwd,
        forms,
        orchestration,
    } = saved;
    let binding = store.latest_binding(logical_session_id).await?;
    let harness = registry.harness(&binding.harness_id)?;
    ensure!(
        harness.wire_cwd(local_cwd)? == binding.cwd,
        t!(WORKSPACE_BINDING_MISMATCH).to_string()
    );
    let (connection, delegation) =
        open_lead_connection(registry, harness, local_cwd, orchestration.as_ref(), forms).await?;
    let resumed = connection
        .resume_session(&binding.cwd, &binding.native_session_id, delegation)
        .await;
    let native_error = match resumed {
        Ok(session) => return Ok(session),
        Err(error) if error.is::<NativeSessionNotIdle>() => return Err(error),
        Err(error) => error,
    };
    log_error(
        "live_session",
        "native_resume_failed",
        format!("native harness resume failed: {native_error:#}"),
        &LogFields::new()
            .session(logical_session_id.to_string())
            .harness(binding.harness_id.clone()),
    );
    let (session, events) = Box::pin(stage_switch(
        SwitchContext {
            store,
            logical_session_id,
            registry,
            local_cwd,
        },
        HandoffSource {
            harness_id: &binding.harness_id,
            is_local: true,
        },
        &binding.harness_id,
        orchestration,
    ))
    .await?;
    record_switch(store, logical_session_id, session, events).await
}
