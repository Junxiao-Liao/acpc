use std::time::Duration;

use acpc_protocol::events::Event;
use anyhow::{anyhow, ensure};
use rust_i18n::t;
use tokio::time::timeout;
use uuid::Uuid;

use super::strings::{
    INVALID_SWITCH_SOURCE_TARGET, SESSION_CLOSED_DURING_SWITCH, SWITCH_CANCELLED, SWITCH_TIMED_OUT,
};
use crate::approvals::DecisionBroker;
use crate::handoff::{HandoffSource, record_switch, stage_switch};
use crate::live_session::handle::Shared;
use crate::live_session::switch_request::SwitchRequest;
use crate::local_events::LocalEventStore;
use crate::registry::ActiveOrchestration;
use crate::session::Session;

pub(super) struct SwitchArgs<'a> {
    pub store: &'a LocalEventStore,
    pub id: Uuid,
    pub shared: &'a Shared,
    pub broker: &'a DecisionBroker,
}

pub(super) async fn switch(
    session: &mut Session,
    args: SwitchArgs<'_>,
    mut request: SwitchRequest,
    orchestration: Option<ActiveOrchestration>,
) -> bool {
    let result = Box::pin(replace_session(session, &args, &mut request, orchestration)).await;
    let succeeded = result.is_ok();
    if succeeded {
        args.broker.clear_grants().await;
    }
    args.shared.admission.lock().await.switching = false;
    let _ = request.reply.send(result);
    succeeded
}

async fn replace_session(
    session: &mut Session,
    args: &SwitchArgs<'_>,
    request: &mut SwitchRequest,
    orchestration: Option<ActiveOrchestration>,
) -> anyhow::Result<()> {
    let SwitchArgs {
        store,
        id,
        shared,
        broker,
    } = *args;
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
    let next_mode = replacement
        .approval_policy()
        .map(str::to_owned)
        .or_else(|| {
            replacement
                .controls()
                .mode_option()
                .and_then(|option| option.current_value_str().map(str::to_owned))
        });
    let next_policy = next_mode
        .as_deref()
        .map(|mode| replacement.controls().classify_mode(mode));
    *shared.controls.write().await = replacement.controls().clone();
    *shared.desired_mode.lock().await = next_mode.clone();
    *shared.desired_mode_pending.lock().await = false;
    broker.set_native_auto(replacement.controls().supports_native_auto_mode());
    if let (Some(mode), Some(policy)) = (next_mode.as_deref(), next_policy) {
        broker.set_policy(policy).await;
        let _ = store
            .append(
                id,
                Event::AgentUpdate {
                    update: serde_json::json!({
                        "sessionUpdate": "current_mode_update",
                        "currentModeId": mode,
                    }),
                },
            )
            .await;
    }
    std::mem::replace(session, replacement).shutdown().await;
    Ok(())
}
