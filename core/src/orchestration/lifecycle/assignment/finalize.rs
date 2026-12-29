use std::time::{Duration, SystemTime};

use super::{
    ActiveContext, Arc, AssignmentEnding, AssignmentLaunch, AssignmentOutcomeStatus, ControlShared,
    Failure, FailureKind, ProjectionMeta, ProjectionSender, STATUS_CANCELLED, STATUS_COMPLETED,
    STATUS_FAILED, SubagentOutcome, await_delivery, bounded_report, publish, redact_text,
    scoped_with_meta, session_message, subagent,
};
use crate::turn_queue::{Cancellation, CancellationOrigin};

pub(crate) struct FinalizeAssignmentRequest<'a> {
    pub shared: &'a Arc<ControlShared>,
    pub active: &'a ActiveContext,
    pub worker: &'a str,
    pub spawn_seq: u64,
    pub projection_id: &'a str,
    pub launch: &'a AssignmentLaunch,
    pub model_id: Option<&'a str>,
    pub effort: Option<&'a str>,
    pub native_session_id: Option<&'a str>,
    pub cancellation: &'a Cancellation,
    pub elapsed_ms: u64,
    pub status: AssignmentOutcomeStatus,
    pub failure: Option<Failure>,
    pub report: String,
}

impl FinalizeAssignmentRequest<'_> {
    fn failure_kind(&self) -> Option<FailureKind> {
        self.failure.as_ref().map(|failure| failure.kind)
    }

    fn report_health(&self) {
        let slots = &self.active.config.slots;
        let agent = self.launch.counted_agent();
        match &self.failure {
            Some(failure) => slots.report_failure(agent, failure.clone()),
            None => {
                let now = SystemTime::now();
                let started = now
                    .checked_sub(Duration::from_millis(self.elapsed_ms))
                    .unwrap_or(now);
                slots.report_success(agent, started);
            }
        }
    }
}

struct TerminalProjection {
    wire_cwd: String,
    meta: ProjectionMeta,
}

pub(crate) async fn finalize_assignment(mut request: FinalizeAssignmentRequest<'_>) {
    request.report_health();
    let secrets = [
        request.shared.token.clone(),
        request.shared.endpoint().location,
    ];
    let own_report = redact_text(
        &bounded_report(&std::mem::take(&mut request.report)),
        &secrets,
    );
    let progress = progress_before_stop(&request).await;
    let report = match &progress {
        Some(progress) => interrupted_report(&own_report, &redact_text(progress, &secrets)),
        None => own_report.clone(),
    };
    let failure_reason =
        (request.status == AssignmentOutcomeStatus::Failed).then_some(own_report.as_str());
    log_terminal(request.worker, request.status, request.elapsed_ms, &report);
    let projection = terminal_projection(&request);
    let terminal_reason = match request.status {
        AssignmentOutcomeStatus::Done => "completed",
        AssignmentOutcomeStatus::Failed => "error",
        AssignmentOutcomeStatus::Cancelled => "cancelled",
    };
    let ledger_persisted = persist_terminal(&request, &report).await;
    let _ = publish_terminal(TerminalPublication {
        sender: &request.active.sender,
        parent_scope: &request.active.scope,
        meta: &projection.meta,
        projection_id: request.projection_id,
        worker: request.worker,
        wire_cwd: &projection.wire_cwd,
        stop_reason: terminal_reason,
        failure_reason,
        message: &report,
        elapsed_ms: Some(request.elapsed_ms),
    })
    .await;
    let resumable = ledger_persisted
        && matches!(
            request.status,
            AssignmentOutcomeStatus::Failed | AssignmentOutcomeStatus::Cancelled
        );
    let resume_instruction = resumable
        .then(|| crate::orchestration::policy::resume_instruction(request.projection_id))
        .and_then(Result::ok);
    request
        .shared
        .finish_assignment(
            request.projection_id,
            SubagentOutcome {
                handle: request.projection_id.to_owned(),
                label: request.worker.to_owned(),
                candidate: request.launch.shown_candidate(),
                status: request.status,
                report,
                elapsed_ms: request.elapsed_ms,
                failure_kind: request.failure_kind(),
                resumable,
                resume_instruction,
            },
            nobody_awaits_outcome(&request),
        )
        .await;
}

fn nobody_awaits_outcome(request: &FinalizeAssignmentRequest<'_>) -> bool {
    request.status == AssignmentOutcomeStatus::Cancelled
        && match request.cancellation.origin() {
            CancellationOrigin::SessionShutdown => true,
            CancellationOrigin::ExplicitSubagentCancel => {
                request.active.sender.cancellation.is_cancelled()
            }
            CancellationOrigin::ExplicitTurnCancel
            | CancellationOrigin::SteeringFallbackInterrupt
            | CancellationOrigin::DeliveryOrStorageError
            | CancellationOrigin::TimeoutOrWatchdog
            | CancellationOrigin::ReviewEscalationStalled
            | CancellationOrigin::ParentTurnEnded => false,
        }
}

async fn progress_before_stop(request: &FinalizeAssignmentRequest<'_>) -> Option<String> {
    if request.status == AssignmentOutcomeStatus::Done {
        return None;
    }
    await_delivery(&request.active.sender).await;
    crate::orchestration::recovery::compile_progress_snapshot(
        &request.active.config.store,
        &request.active.config.logical_session_id,
        request.projection_id,
    )
    .await
}

fn interrupted_report(report: &str, progress: &str) -> String {
    crate::orchestration::policy::interrupted_report(report, progress)
        .map_or_else(|_| report.to_owned(), |report| bounded_report(&report))
}

fn log_terminal(worker: &str, status: AssignmentOutcomeStatus, elapsed_ms: u64, report: &str) {
    if status == AssignmentOutcomeStatus::Failed {
        crate::diagnostics::log_error(
            "orchestration",
            "worker_failed",
            format!("worker '{worker}' failed"),
            &crate::diagnostics::LogFields::new()
                .worker(worker.to_owned())
                .details(serde_json::json!({
                    "report": report,
                    "elapsed_ms": elapsed_ms,
                })),
        );
    } else {
        crate::diagnostics::log(
            crate::diagnostics::LogLevel::Info,
            "orchestration",
            "worker_finished",
            format!("worker '{worker}' finished with status {status:?}"),
            &crate::diagnostics::LogFields::new()
                .worker(worker.to_owned())
                .details(serde_json::json!({
                    "status": format!("{status:?}"),
                    "elapsed_ms": elapsed_ms,
                })),
        );
    }
}

fn terminal_projection(request: &FinalizeAssignmentRequest<'_>) -> TerminalProjection {
    let harness = request.launch.harness_id.clone();
    let model = request
        .model_id
        .map(str::to_owned)
        .or_else(|| request.launch.model_id.clone());
    let effort = request
        .effort
        .map(str::to_owned)
        .or_else(|| request.launch.effort.clone());
    let wire_cwd = request
        .active
        .config
        .registry
        .harness(&harness)
        .and_then(|harness| harness.wire_cwd(&request.active.config.local_cwd))
        .unwrap_or("")
        .to_owned();
    let meta = ProjectionMeta::child(
        &request.active.scope,
        request.launch.tier,
        request.worker,
        request.spawn_seq,
    )
    .with_execution(&harness, model.as_deref(), effort.as_deref())
    .with_native_session(request.native_session_id);
    TerminalProjection { wire_cwd, meta }
}

async fn persist_terminal(request: &FinalizeAssignmentRequest<'_>, report: &str) -> bool {
    let status = match request.status {
        AssignmentOutcomeStatus::Done => STATUS_COMPLETED,
        AssignmentOutcomeStatus::Failed => STATUS_FAILED,
        AssignmentOutcomeStatus::Cancelled => STATUS_CANCELLED,
    };
    let ending = AssignmentEnding {
        status,
        failure_kind: request.failure_kind().map(FailureKind::as_str),
        last_summary: report,
        outcome_consumed: nobody_awaits_outcome(request),
        elapsed_ms: request.elapsed_ms,
    };
    let store = &request.active.config.store;
    match store
        .finish_subagent_assignment(request.projection_id, ending)
        .await
    {
        Ok(persisted) => persisted,
        Err(error) => {
            let worker = request.worker;
            crate::diagnostics::log_error(
                "orchestration",
                "worker_terminal_persist_failed",
                format!("worker '{worker}' terminal state could not be persisted"),
                &crate::diagnostics::LogFields::new()
                    .worker(worker.to_owned())
                    .details(serde_json::json!({
                        "error": format!("{error:#}"),
                    })),
            );
            false
        }
    }
}

pub(crate) struct TerminalPublication<'a> {
    pub sender: &'a ProjectionSender,
    pub parent_scope: &'a str,
    pub meta: &'a ProjectionMeta,
    pub projection_id: &'a str,
    pub worker: &'a str,
    pub wire_cwd: &'a str,
    pub stop_reason: &'a str,
    pub failure_reason: Option<&'a str>,
    pub message: &'a str,
    pub elapsed_ms: Option<u64>,
}

pub(crate) async fn publish_terminal(publication: TerminalPublication<'_>) -> anyhow::Result<()> {
    let TerminalPublication {
        sender,
        parent_scope,
        meta,
        projection_id,
        worker,
        wire_cwd,
        stop_reason,
        failure_reason,
        message,
        elapsed_ms,
    } = publication;
    let mut terminal_message = session_message(projection_id, parent_scope, message);
    if let Some(map) = terminal_message.as_object_mut() {
        map.insert(
            "terminalStopReason".to_owned(),
            serde_json::json!(stop_reason),
        );
        if let Some(reason) = failure_reason {
            map.insert("failureReason".to_owned(), serde_json::json!(reason));
        }
    }
    publish(
        sender,
        scoped_with_meta(parent_scope, meta, terminal_message),
    )
    .await?;
    publish(
        sender,
        scoped_with_meta(
            parent_scope,
            meta,
            subagent(
                projection_id,
                worker,
                wire_cwd,
                serde_json::json!({"state":"idle","stopReason":stop_reason}),
                elapsed_ms,
            ),
        ),
    )
    .await
}
