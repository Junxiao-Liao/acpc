use super::{
    ActiveContext, Arc, AssignmentLaunch, AssignmentSpec, ChildSession, ControlShared, FailureKind,
    ParentLink, ProjectionMeta, STATUS_ORPHANED, StartupFailure, Tier, WorkingTurn, publish,
    refused, scoped_with_meta, session_message, subagent,
};
use crate::orchestration::boards::BoardSeat;
use crate::orchestration::child::control_of_child;
use crate::orchestration::usage_update::UsagePatch;
use acpc_protocol::approval_mode::ApprovalPolicy;
use acpc_protocol::events::Event;
use acpc_protocol::negotiation::Version;

const CANCELLED_START_GRACE: std::time::Duration = std::time::Duration::from_secs(2);

#[derive(Clone)]
pub(crate) struct OpeningProjection {
    pub projection_id: String,
    pub worker: String,
    pub harness: String,
    pub tier: Tier,
    pub wire_cwd: String,
    pub meta: ProjectionMeta,
}

pub(crate) async fn open_assignment(
    shared: Arc<ControlShared>,
    active: ActiveContext,
    spec: &AssignmentSpec,
    launch: &AssignmentLaunch,
    turn: &Arc<WorkingTurn>,
) -> Result<ChildSession, StartupFailure> {
    let opening_projection = &turn.opening;
    let assignment_token = &turn.cancellation;
    shared
        .wait_until_closed(&opening_projection.projection_id)
        .await;
    let mut native_resume_session_id = native_resume_target(&active, spec, launch).await;
    let has_native_resume = native_resume_session_id.is_some();
    let mut recovery_context = if has_native_resume {
        None
    } else {
        compile_spec_recovery_context(&active, spec).await
    };
    let opening = open_child_with_resume(
        &active,
        spec,
        launch,
        opening_projection,
        &mut native_resume_session_id,
        &mut recovery_context,
    );
    tokio::pin!(opening);
    let mut cancelled_while_opening = false;
    let opened = tokio::select! {
        biased;
        _ = assignment_token.cancelled() => {
            cancelled_while_opening = true;
            None
        }
        opened = &mut opening => Some(opened),
    };
    let opened = match opened {
        Some(opened) => opened,
        None => tokio::time::timeout(CANCELLED_START_GRACE, opening)
            .await
            .unwrap_or_else(|_| Err(StartupFailure::cancelled().error)),
    };
    let mut child = match opened {
        Ok(child) => child,
        Err(error) => {
            let cancelled = cancelled_while_opening || assignment_token.is_cancelled();
            return Err(StartupFailure {
                error: refused(&error, FailureKind::StartRefused),
                cancelled,
            });
        }
    };
    let native_session_id = child.native_session_id().map(str::to_owned);
    persist_native_session(&active, opening_projection, native_session_id.as_deref()).await;
    log_worker_spawned(
        &child,
        spec,
        opening_projection,
        native_session_id.as_deref(),
        has_native_resume,
    );
    if let Err(error) = apply_opening_mode(&mut child, &active).await {
        child.shutdown().await;
        return Err(StartupFailure {
            error: refused(&error, FailureKind::StartRefused),
            cancelled: cancelled_while_opening || assignment_token.is_cancelled(),
        });
    }
    warn_about_looser_mode(&shared, &active, opening_projection, &child).await;
    publish_current_model(
        &active,
        opening_projection,
        &child,
        native_session_id.as_deref(),
    )
    .await;
    if !active.is_research_run() {
        child.control.shared().set_parent(ParentLink {
            control: Arc::clone(&shared),
            assignment_handle: opening_projection.projection_id.clone(),
        });
    }
    if let Some(native) = child.native.as_mut() {
        native.working_turn = Some(Arc::clone(turn));
    }
    shared
        .set_assignment_state(
            &opening_projection.projection_id,
            acpc_protocol::orchestration::AssignmentLifecycle::Running,
        )
        .await;
    Ok(child)
}

pub(crate) fn opening_projection(
    active: &ActiveContext,
    spec: &AssignmentSpec,
    launch: &AssignmentLaunch,
) -> OpeningProjection {
    let harness = launch.harness_id.clone();
    let wire_cwd = active
        .config
        .registry
        .harness(&harness)
        .and_then(|harness| harness.wire_cwd(&active.config.local_cwd))
        .unwrap_or("")
        .to_owned();
    let meta = ProjectionMeta::child(&active.scope, launch.tier, &spec.worker, spec.spawn_seq)
        .with_execution(
            &harness,
            launch.model_id.as_deref(),
            launch.effort.as_deref(),
        );
    OpeningProjection {
        projection_id: spec.handle.clone(),
        worker: spec.worker.clone(),
        harness,
        tier: launch.tier,
        wire_cwd,
        meta,
    }
}

pub(crate) async fn publish_state(
    active: &ActiveContext,
    opening: &OpeningProjection,
    state: serde_json::Value,
) {
    let _ = publish(
        &active.sender,
        scoped_with_meta(
            &active.scope,
            &opening.meta,
            subagent(
                &opening.projection_id,
                &opening.worker,
                &opening.wire_cwd,
                state,
                None,
            ),
        ),
    )
    .await;
}

pub(crate) async fn publish_task(active: &ActiveContext, opening: &OpeningProjection, task: &str) {
    let _ = publish(
        &active.sender,
        scoped_with_meta(
            &opening.projection_id,
            &opening.meta,
            session_message(&active.scope, &opening.projection_id, task),
        ),
    )
    .await;
}

async fn open_child_with_resume(
    active: &ActiveContext,
    spec: &AssignmentSpec,
    launch: &AssignmentLaunch,
    opening: &OpeningProjection,
    native_resume_session_id: &mut Option<String>,
    recovery_context: &mut Option<String>,
) -> anyhow::Result<ChildSession> {
    loop {
        let opened = Box::pin(ChildSession::open(
            crate::orchestration::child::ChildOpenRequest {
                config: &active.config,
                harness_id: &opening.harness,
                model_id: launch.model_id.as_deref(),
                effort: launch.effort.as_deref(),
                projection_id: opening.projection_id.clone(),
                tier: opening.tier,
                control: control_of_child(
                    active.research_seat_for(opening.tier),
                    board_seat(active, spec, opening.tier),
                    spec.tool_rights.clone(),
                ),
                worker_name: opening.worker.clone(),
                spawn_seq: spec.spawn_seq,
                parent_scope: active.scope.clone(),
                native_resume_session_id: native_resume_session_id.as_deref(),
                recovery_context: recovery_context.as_deref(),
            },
        ))
        .await;
        match opened {
            Err(error) if native_resume_session_id.is_some() => {
                crate::diagnostics::log(
                    crate::diagnostics::LogLevel::Info,
                    "orchestration",
                    "worker_native_resume_fallback",
                    format!(
                        "worker '{}' native resume unavailable; using semantic handoff",
                        opening.worker
                    ),
                    &crate::diagnostics::LogFields::new()
                        .worker(opening.worker.clone())
                        .harness(opening.harness.clone())
                        .details(serde_json::json!({
                            "error": format!("{error:#}"),
                        })),
                );
                *native_resume_session_id = None;
                *recovery_context = compile_spec_recovery_context(active, spec).await;
            }
            opened => return opened,
        }
    }
}

fn board_seat(active: &ActiveContext, spec: &AssignmentSpec, tier: Tier) -> Option<BoardSeat> {
    Some(BoardSeat {
        boards: active.config.boards.clone()?,
        board: spec.board.clone()?,
        member: spec.handle.clone(),
        delegates: tier != Tier::Worker,
    })
}

pub(super) async fn persist_native_session(
    active: &ActiveContext,
    opening: &OpeningProjection,
    native_session_id: Option<&str>,
) {
    if let Some(native_session_id) = native_session_id
        && let Err(error) = active
            .config
            .store
            .bind_subagent_native_session(&opening.projection_id, native_session_id)
            .await
    {
        crate::diagnostics::log_error(
            "orchestration",
            "worker_native_session_persist_failed",
            format!(
                "worker '{}' native session binding could not be persisted",
                opening.worker
            ),
            &crate::diagnostics::LogFields::new()
                .worker(opening.worker.clone())
                .harness(opening.harness.clone())
                .details(serde_json::json!({
                    "error": format!("{error:#}"),
                })),
        );
    }
}

fn log_worker_spawned(
    child: &ChildSession,
    spec: &AssignmentSpec,
    opening: &OpeningProjection,
    native_session_id: Option<&str>,
    native_resumed: bool,
) {
    crate::diagnostics::log(
        crate::diagnostics::LogLevel::Info,
        "orchestration",
        "worker_spawned",
        format!("worker '{}' session opened", opening.worker),
        &crate::diagnostics::LogFields::new()
            .worker(opening.worker.clone())
            .harness(opening.harness.clone())
            .details(serde_json::json!({
                "spawn_seq": spec.spawn_seq,
                "tier": format!("{:?}", opening.tier),
                "model": child.model_id,
                "effort": child.effort,
                "native_session_id": native_session_id,
                "resumed": spec.resume_record.is_some(),
                "native_resumed": native_resumed,
            })),
    );
}

pub(super) async fn apply_opening_mode(
    child: &mut ChildSession,
    active: &ActiveContext,
) -> anyhow::Result<()> {
    let Some(broker) = active.sender.broker.as_ref() else {
        return Ok(());
    };
    let shared = child.control.shared();
    let policy = if shared.checks_citations() || shared.tool_limits().is_some() {
        ApprovalPolicy::Manual
    } else {
        broker.policy().await
    };
    match child.native.as_mut() {
        Some(native) => native.set_mode(policy.as_str()).await.map(|_| ()),
        None => Ok(()),
    }
}

async fn warn_about_looser_mode(
    shared: &ControlShared,
    active: &ActiveContext,
    opening: &OpeningProjection,
    child: &ChildSession,
) {
    let (Some(native), Some(broker)) = (child.native.as_ref(), active.sender.broker.as_ref())
    else {
        return;
    };
    let Some(notice) = native.notice_if_looser_than(broker.policy().await) else {
        return;
    };
    if !shared.first_warning_about(&opening.harness) {
        return;
    }
    publish_notice(active, opening, "warning", &notice).await;
}

pub(crate) async fn publish_notice(
    active: &ActiveContext,
    opening: &OpeningProjection,
    severity: &str,
    message: &str,
) {
    let _ = publish(
        &active.sender,
        scoped_with_meta(
            &opening.projection_id,
            &opening.meta,
            serde_json::json!({
                "sessionUpdate": "notice",
                "severity": severity,
                "message": message,
            }),
        ),
    )
    .await;
}

pub(super) async fn publish_current_model(
    active: &ActiveContext,
    opening: &OpeningProjection,
    child: &ChildSession,
    native_session_id: Option<&str>,
) {
    let actual_meta = ProjectionMeta::child(
        &active.scope,
        opening.tier,
        &opening.worker,
        child.spawn_seq,
    )
    .with_execution(
        &opening.harness,
        child.model_id.as_deref(),
        child.effort.as_deref(),
    )
    .with_native_session(native_session_id);
    let _ = publish(
        &active.sender,
        scoped_with_meta(
            &opening.projection_id,
            &actual_meta,
            serde_json::json!({
                "sessionUpdate":"current_model_update",
                "currentModelId":child.model_id,
            }),
        ),
    )
    .await;
}

async fn native_resume_target(
    active: &ActiveContext,
    spec: &AssignmentSpec,
    launch: &AssignmentLaunch,
) -> Option<String> {
    let record = spec.resume_record.as_ref()?;
    if record.harness_id != launch.harness_id {
        return None;
    }
    let failure_kind = record.failure_kind.as_deref().and_then(FailureKind::parse);
    let session_is_lost =
        record.status != STATUS_ORPHANED && failure_kind.is_some_and(|kind| !kind.keeps_session());
    if session_is_lost || context_was_full(active, &spec.handle).await {
        return None;
    }
    record.native_session_id.clone()
}

async fn context_was_full(active: &ActiveContext, handle: &str) -> bool {
    let config = &active.config;
    let events = config
        .store
        .child_orchestration_events(&config.logical_session_id, handle)
        .await
        .unwrap_or_default();
    events
        .iter()
        .rev()
        .find_map(|event| match event {
            Event::OrchestrationUpdate { session_id, update } if session_id == handle => {
                UsagePatch::parse(update, Version::V1)
            }
            _ => None,
        })
        .is_some_and(|usage| usage.context.nearly_full())
}

async fn compile_spec_recovery_context(
    active: &ActiveContext,
    spec: &AssignmentSpec,
) -> Option<String> {
    let record = spec.resume_record.as_ref()?;
    crate::orchestration::recovery::compile_recovery_context(
        &active.config.store,
        &active.config.logical_session_id,
        record,
        &active.config.local_cwd,
    )
    .await
}
