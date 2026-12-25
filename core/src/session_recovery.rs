use std::path::Path;

use acpc_protocol::events::Event;
use rust_i18n::t;
use uuid::Uuid;

use crate::diagnostics::{LogFields, log_error};
use crate::driver_error::{DriverError, classify_driver_error};
use crate::handoff::{HandoffSource, SwitchContext, record_switch, stage_switch};
use crate::local_events::LocalEventStore;
use crate::logical_resume::resume_logical_session;
use crate::registry::ActiveOrchestration;
use crate::session::Session;
use crate::strings::session_recovery::IDLE_HARNESS_DISCONNECTED;

pub struct LostSession<'a> {
    pub store: &'a LocalEventStore,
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
    let update = serde_json::json!({"sessionUpdate": "session_notice", "message": message});
    let _ = store
        .append(logical_session_id, Event::AgentUpdate { update })
        .await;
    message
}

pub async fn reopen_lost_session(lost: LostSession<'_>) -> anyhow::Result<Session> {
    let LostSession {
        store,
        logical_session_id,
        local_cwd,
        forms,
        orchestration,
    } = lost;
    let binding = store.latest_binding(logical_session_id).await?;
    let registry = store.load_registry().await?;
    let harness = registry.harness(&binding.harness_id)?;
    let resumed =
        resume_logical_session(harness, local_cwd, &binding, forms, orchestration.as_ref()).await;
    let native_error = match resumed {
        Ok(session) => return Ok(session),
        Err(error) => error,
    };
    log_error(
        "live_session",
        "native_resume_failed",
        format!("native harness resume failed during idle recovery: {native_error:#}"),
        &LogFields::new()
            .session(logical_session_id.to_string())
            .harness(binding.harness_id.clone()),
    );
    let (session, events) = Box::pin(stage_switch(
        SwitchContext {
            store,
            logical_session_id,
            registry: &registry,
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
