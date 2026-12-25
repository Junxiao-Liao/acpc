use std::time::Duration;

use anyhow::{anyhow, ensure};
use rust_i18n::t;
use tokio::time::timeout;

use super::strings::{
    INVALID_SWITCH_SOURCE_TARGET, SESSION_CLOSED_DURING_SWITCH, SWITCH_CANCELLED, SWITCH_TIMED_OUT,
};
use crate::handoff::{HandoffSource, record_switch, stage_switch};
use crate::live_session::driver_turn::ModeOwner;
use crate::live_session::switch_request::SwitchRequest;
use crate::registry::ActiveOrchestration;
use crate::session::Session;

pub(super) async fn switch(
    session: &mut Session,
    owner: ModeOwner<'_>,
    mut request: SwitchRequest,
    orchestration: Option<ActiveOrchestration>,
) -> bool {
    let result = Box::pin(replace_session(
        session,
        &owner,
        &mut request,
        orchestration,
    ))
    .await;
    let succeeded = result.is_ok();
    if succeeded {
        owner.broker.clear_grants().await;
    }
    owner.shared.admission.lock().await.switching = false;
    let _ = request.reply.send(result);
    succeeded
}

async fn replace_session(
    session: &mut Session,
    owner: &ModeOwner<'_>,
    request: &mut SwitchRequest,
    orchestration: Option<ActiveOrchestration>,
) -> anyhow::Result<()> {
    let ModeOwner {
        store,
        logical_session_id: id,
        shared,
        ..
    } = *owner;
    let binding = store.latest_binding(id).await?;
    ensure!(
        binding.native_session_id == session.native_id && binding.harness_id != request.target,
        t!(INVALID_SWITCH_SOURCE_TARGET).to_string()
    );
    let _ = request.registry.harness(&request.target)?;
    let prepared = stage_switch(
        crate::handoff::SwitchContext {
            store,
            logical_session_id: id,
            registry: &request.registry,
            local_cwd: &request.cwd,
        },
        HandoffSource {
            harness_id: &binding.harness_id,
            is_local: true,
        },
        &request.target,
        orchestration,
    );
    let (replacement, events) = tokio::select! {
        biased;
        _ = shared.cancellation.cancelled() => {
            return Err(anyhow!(t!(SESSION_CLOSED_DURING_SWITCH).to_string()));
        }
        _ = request.reply.closed() => {
            return Err(anyhow!(t!(SWITCH_CANCELLED).to_string()));
        }
        result = timeout(Duration::from_secs(90), prepared) => {
            result.map_err(|_| anyhow!(t!(SWITCH_TIMED_OUT).to_string()))??
        }
    };
    let replacement = record_switch(store, id, replacement, events).await?;
    *shared.controls.write().await = replacement.controls().clone();
    owner.adopt_changed_mode(&replacement).await;
    std::mem::replace(session, replacement).shutdown().await;
    Ok(())
}
