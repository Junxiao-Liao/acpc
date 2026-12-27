use std::mem;

use acpc_protocol::events::Event;
use acpc_protocol::orchestration::Tier;
use anyhow::anyhow;
use rust_i18n::t;
use serde_json::json;

use super::driver::{DriverInput, HarnessState, recover_harness};
use super::driver_turn::mode::mode_update;
use super::driver_turn::orchestration_plan;
use super::strings::{
    ACTION_HARNESS, ACTION_MODEL, ACTION_THOUGHT_LEVEL, CHANGE_FAILED, SESSION_RECOVERY_UNAVAILABLE,
};
use super::switch_driver;
use super::switch_request::{ModelConfigRequest, ModelConfigRequestKind, SwitchRequest};
use super::waiting_changes::{HarnessChange, WaitingChanges};
use crate::model_effort::{
    persist_remembered_thought_level, record_session_model_effort_options,
    restore_remembered_thought_level_for_tier,
};
use crate::orchestration::OrchestrationSession;
use crate::registry::ActiveOrchestration;
use crate::session::Session;
use crate::session_notice::session_notice;

pub(super) struct ChangeTarget<'a> {
    pub harness: &'a mut HarnessState,
    pub forms: bool,
    pub orch_session: &'a mut Option<OrchestrationSession>,
    pub last_orch: &'a mut Option<ActiveOrchestration>,
}

pub(super) async fn change_settings(
    target: &mut ChangeTarget<'_>,
    input: &mut DriverInput,
) -> anyhow::Result<bool> {
    if let Ok(request) = input.switches.try_recv() {
        answer_switch(target, input, request).await;
        return Ok(true);
    }
    if let Ok(request) = input.model_configs.try_recv() {
        answer_model_config(target, input, request).await;
        return Ok(true);
    }
    apply_waiting_changes(target, input).await
}

pub(super) async fn answer_switch(
    target: &mut ChangeTarget<'_>,
    input: &DriverInput,
    mut request: SwitchRequest,
) {
    let given_up = request.reply.closed();
    let result = Box::pin(change_harness(target, input, &request.change, given_up)).await;
    input.shared.admission.lock().await.switching = false;
    let _ = request.reply.send(result);
}

pub(super) async fn answer_model_config(
    target: &mut ChangeTarget<'_>,
    input: &DriverInput,
    request: ModelConfigRequest,
) {
    let result = Box::pin(change_model_config(target, input, &request.kind)).await;
    input.shared.admission.lock().await.switching = false;
    let _ = request.reply.send(result);
}

#[expect(
    clippy::await_holding_invalid_type,
    reason = "the applied changes are announced before anybody can add new ones"
)]
async fn apply_waiting_changes(
    target: &mut ChangeTarget<'_>,
    input: &DriverInput,
) -> anyhow::Result<bool> {
    let waiting = {
        let mut admission = input.shared.admission.lock().await;
        let waiting = mem::take(&mut admission.waiting_changes);
        if waiting.is_empty() {
            return Ok(false);
        }
        admission.switching = true;
        waiting
    };
    let failure = apply_in_order(target, input, waiting).await.err();
    let mut admission = input.shared.admission.lock().await;
    admission.switching = false;
    let notice = failure.map(|(action, error)| {
        let error = format!("{error:#}");
        session_notice(t!(CHANGE_FAILED, action = t!(action), error = error))
    });
    let controls = input.shared.controls.read().await.to_update();
    let mode = input
        .shared
        .desired_mode
        .lock()
        .await
        .mode
        .as_deref()
        .map(mode_update);
    let updates = [notice, Some(controls), mode].into_iter().flatten();
    let mut events: Vec<_> = updates
        .map(|update| Event::AgentUpdate { update })
        .collect();
    events.push(admission.waiting_changes.event());
    for event in events {
        input
            .store
            .enqueue_update(input.logical_session_id, event)
            .await?;
    }
    Ok(true)
}

async fn apply_in_order(
    target: &mut ChangeTarget<'_>,
    input: &DriverInput,
    waiting: WaitingChanges,
) -> Result<(), (&'static str, anyhow::Error)> {
    if let Some(change) = &waiting.harness {
        Box::pin(change_harness(
            target,
            input,
            change,
            std::future::pending(),
        ))
        .await
        .map_err(|error| (ACTION_HARNESS, error))?;
    }
    let model = waiting.model_id.map(ModelConfigRequestKind::SelectModel);
    let effort = waiting
        .thought_level
        .map(ModelConfigRequestKind::SetThoughtLevel);
    for (action, kind) in [(ACTION_MODEL, model), (ACTION_THOUGHT_LEVEL, effort)] {
        if let Some(kind) = kind {
            Box::pin(change_model_config(target, input, &kind))
                .await
                .map_err(|error| (action, error))?;
        }
    }
    Ok(())
}

async fn change_harness(
    target: &mut ChangeTarget<'_>,
    input: &DriverInput,
    change: &HarnessChange,
    given_up: impl Future<Output = ()>,
) -> anyhow::Result<()> {
    let session = connected(target, input).await?;
    let orchestration = orchestration_plan(input).await?.map(|plan| plan.active);
    Box::pin(switch_driver::switch(
        session,
        input.mode_owner(),
        change,
        given_up,
        orchestration,
    ))
    .await?;
    if let Some(orchestration) = target.orch_session.take() {
        orchestration.shutdown().await;
    }
    *target.last_orch = None;
    Ok(())
}

async fn change_model_config(
    target: &mut ChangeTarget<'_>,
    input: &DriverInput,
    kind: &ModelConfigRequestKind,
) -> anyhow::Result<()> {
    let session = connected(target, input).await?;
    match kind {
        ModelConfigRequestKind::SelectModel(model_id) => {
            session.set_model(model_id).await?;
            follow_model(session, input, model_id).await;
        }
        ModelConfigRequestKind::SetThoughtLevel(level) => {
            session.set_thought_level(level).await?;
            persist_remembered_thought_level(
                session,
                &input.store,
                input.logical_session_id,
                level,
            )
            .await;
        }
        ModelConfigRequestKind::SetMode(mode_id) => {
            session.set_mode(mode_id).await?;
            input.mode_owner().adopt_changed_mode(session).await;
        }
    }
    *input.shared.controls.write().await = session.controls().clone();
    Ok(())
}

async fn connected<'a>(
    target: &'a mut ChangeTarget<'_>,
    input: &DriverInput,
) -> anyhow::Result<&'a mut Session> {
    Box::pin(recover_harness(target.harness, input, target.forms)).await?;
    target
        .harness
        .connected_mut()
        .ok_or_else(|| anyhow!(t!(SESSION_RECOVERY_UNAVAILABLE).to_string()))
}

async fn follow_model(session: &mut Session, input: &DriverInput, model_id: &str) {
    let update = json!({
        "sessionUpdate": "current_model_update",
        "currentModelId": model_id,
    });
    let _ = input
        .store
        .enqueue_update(input.logical_session_id, Event::AgentUpdate { update })
        .await;
    if let Ok(binding) = input.store.latest_binding(input.logical_session_id).await {
        record_session_model_effort_options(session, &input.store, &binding.harness_id).await;
        restore_remembered_thought_level_for_tier(
            session,
            &input.store,
            &binding.harness_id,
            Some(model_id),
            Some(Tier::Lead),
        )
        .await;
    }
}
