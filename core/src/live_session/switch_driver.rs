use std::time::Duration;

use anyhow::{anyhow, ensure};
use rust_i18n::t;
use tokio::time::timeout;

use super::strings::{
    ACTION_HARNESS, INVALID_SWITCH_SOURCE_TARGET, SESSION_CLOSED_DURING_CHANGE, SWITCH_CANCELLED,
    SWITCH_TIMED_OUT,
};
use crate::handoff::{HandoffSource, SwitchContext, record_switch, stage_switch};
use crate::live_session::driver_turn::ModeOwner;
use crate::live_session::waiting_changes::HarnessChange;
use crate::registry::ActiveOrchestration;
use crate::session::Session;

pub(super) async fn switch(
    session: &mut Session,
    owner: ModeOwner<'_>,
    change: &HarnessChange,
    given_up: impl Future<Output = ()>,
    orchestration: Option<ActiveOrchestration>,
) -> anyhow::Result<()> {
    let ModeOwner {
        store,
        logical_session_id: id,
        shared,
        broker,
    } = owner;
    let binding = store.latest_binding(id).await?;
    ensure!(
        binding.native_session_id == session.native_id && binding.harness_id != change.target,
        t!(INVALID_SWITCH_SOURCE_TARGET).to_string()
    );
    let _ = change.registry.harness(&change.target)?;
    let prepared = stage_switch(
        SwitchContext {
            store,
            logical_session_id: id,
            registry: &change.registry,
            local_cwd: &change.cwd,
        },
        HandoffSource {
            harness_id: &binding.harness_id,
            is_local: true,
        },
        &change.target,
        orchestration,
    );
    let (replacement, events) = tokio::select! {
        biased;
        _ = shared.cancellation.cancelled() => {
            return Err(anyhow!(t!(SESSION_CLOSED_DURING_CHANGE, action = t!(ACTION_HARNESS)).to_string()));
        }
        _ = given_up => {
            return Err(anyhow!(t!(SWITCH_CANCELLED).to_string()));
        }
        result = timeout(Duration::from_secs(90), prepared) => {
            result.map_err(|_| anyhow!(t!(SWITCH_TIMED_OUT).to_string()))??
        }
    };
    let replacement = record_switch(store, id, replacement, events).await?;
    *shared.controls.write().await = replacement.controls().clone();
    if !*shared.desired_mode_pending.lock().await {
        owner.adopt_changed_mode(&replacement).await;
    }
    broker.clear_grants().await;
    std::mem::replace(session, replacement).shutdown().await;
    Ok(())
}
