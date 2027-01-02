use std::sync::atomic::AtomicUsize;
use std::time::SystemTime;

use rust_i18n::t;
use serde_json::json;

use super::{
    ActiveContext, Arc, AssignmentFinish, AssignmentLaunch, AssignmentOutcomeStatus,
    AssignmentSpec, ControlShared, Duration, Failure, FailureKind, FailuresInVain, Instant,
    OnceLock, OpenedAttempt, StartupFailure, TimeLimits, WorkingTurn, await_delivery,
    finalize_assignment, open_assignment, opening_projection, publish_notice, publish_state,
    publish_task, run_opened_attempt, step_after_failure,
};
use crate::failure::{NextStep, failure_of};
use crate::local_events::subagent_assignments::{AssignmentPlace, STATUS_FAILED};
use crate::orchestration::concurrency::{QueuedTurn, SignsOfLife, SlotTicket, WorkClock};
use crate::orchestration::policy::{cancelled_report, resume_default_guidance};
use crate::orchestration::projection::queued_state;
use crate::orchestration::strings::{WORKER_MOVED, WORKER_TRIES_AGAIN};
use crate::research::ResearchRole;
use crate::turn_queue::Cancellation;

pub(super) struct SlotPlace {
    pub ticket: SlotTicket,
    pub queued: Option<QueuedTurn>,
}

pub(super) struct AttemptEnd {
    pub result: Result<String, Failure>,
    pub refused_to_start: bool,
    pub cancelled: bool,
    pub model_id: Option<String>,
    pub effort: Option<String>,
    pub native_session_id: Option<String>,
}

enum AttemptResult {
    Ended(AttemptEnd),
    MovesBeforeStart(AssignmentLaunch, Failure),
}

pub(super) struct Attempts {
    shared: Arc<ControlShared>,
    active: ActiveContext,
    cancellation: Cancellation,
    clock: WorkClock,
    signs_of_life: SignsOfLife,
    timeout_hit: Arc<OnceLock<String>>,
    spec: AssignmentSpec,
    launch: AssignmentLaunch,
    clock_at_start: Duration,
    clock_at_arrival: Duration,
    working_time: Duration,
    task_is_shown: bool,
    failures_in_vain: FailuresInVain,
    moved_from: Option<String>,
}

impl Attempts {
    pub(super) fn new(
        shared: Arc<ControlShared>,
        active: ActiveContext,
        spec: AssignmentSpec,
        launch: AssignmentLaunch,
        cancellation: Cancellation,
    ) -> Self {
        let clock = match active.research_seat_for(launch.tier) {
            Some(seat) if seat.role == ResearchRole::Lead => seat.handle.clock,
            _ => WorkClock::new(),
        };
        let worked = clock.worked();
        Self {
            signs_of_life: active.sender.signs_of_life.of_new_worker(),
            shared,
            active,
            cancellation,
            clock,
            timeout_hit: Arc::new(OnceLock::new()),
            spec,
            launch,
            clock_at_start: worked,
            clock_at_arrival: worked,
            working_time: Duration::ZERO,
            task_is_shown: false,
            failures_in_vain: FailuresInVain::default(),
            moved_from: None,
        }
    }

    pub(super) async fn run(mut self, mut place: SlotPlace) {
        let end = loop {
            let progress_before = self.signs_of_life.progress();
            let finished_tools_before = self.signs_of_life.finished_tools();
            let end = match Box::pin(self.attempt(place)).await {
                AttemptResult::Ended(end) => end,
                AttemptResult::MovesBeforeStart(launch, failure) => {
                    self.move_to(launch, &failure).await;
                    match self.enter_again().await {
                        Some(entered) => place = entered,
                        None => break self.not_started(&StartupFailure::cancelled()),
                    }
                    continue;
                }
            };
            let Err(failure) = &end.result else {
                break end;
            };
            if end.cancelled || self.cancellation.is_cancelled() {
                break end;
            }
            let worked = self.signs_of_life.progress() > progress_before;
            let finished_tools = self.signs_of_life.finished_tools() > finished_tools_before;
            let failure = failure.clone();
            self.failures_in_vain
                .record(&self.launch, failure.kind, finished_tools);
            let next = self.next_step(&failure, worked).await;
            if matches!(next, NextStep::Report) {
                break end;
            }
            if worked && let Err(error) = self.hand_over(&failure).await {
                crate::diagnostics::log_error(
                    "orchestration",
                    "worker_hand_over_failed",
                    format!("{error:#}"),
                    &crate::diagnostics::LogFields::new().worker(self.spec.worker.clone()),
                );
                break end;
            }
            match next {
                NextStep::MoveTo(launch) => self.move_to(launch, &failure).await,
                NextStep::Wait | NextStep::Report => self.stay(&failure).await,
            }
            match self.enter_again().await {
                Some(entered) => place = entered,
                None => break self.not_started(&StartupFailure::cancelled()),
            }
        };
        Box::pin(self.finish(end)).await;
    }

    async fn attempt(&mut self, place: SlotPlace) -> AttemptResult {
        let SlotPlace { ticket, queued } = place;
        let opening = opening_projection(&self.active, &self.spec, &self.launch);
        let state = queued.as_ref().map_or_else(
            || serde_json::json!({"state":"running"}),
            |queued| queued_state(&queued.limit),
        );
        publish_state(&self.active, &opening, state).await;
        if !std::mem::replace(&mut self.task_is_shown, true) {
            publish_task(&self.active, &opening, &self.spec.task).await;
        }
        let turn = Arc::new(WorkingTurn {
            shared: Arc::clone(&self.shared),
            active: self.active.clone(),
            opening,
            agent: self.launch.counted_agent(),
            ticket,
            cancellation: self.cancellation.clone(),
            clock: self.clock.clone(),
            open_decisions: AtomicUsize::new(0),
            signs_of_life: self.signs_of_life.clone(),
        });
        let waited_for_slot = queued.is_some();
        if let Some(queued) = queued {
            turn.wait_to_start(queued).await;
            if let Some((launch, failure)) = self.better_candidate_by_now().await {
                turn.finish();
                return AttemptResult::MovesBeforeStart(launch, failure);
            }
        }
        let waited = turn.wait_for_candidate().await || waited_for_slot;
        let started = Instant::now();
        let started_at = SystemTime::now();
        let time_limits = self.time_limits(&turn);
        let opened = if waited && self.cancellation.is_cancelled() {
            Err(StartupFailure::cancelled())
        } else {
            if waited {
                let running = serde_json::json!({"state":"running"});
                publish_state(&self.active, &turn.opening, running).await;
            }
            Box::pin(open_assignment(
                Arc::clone(&self.shared),
                self.active.clone(),
                &self.spec,
                &self.launch,
                &turn,
            ))
            .await
        };
        let end = match opened {
            Err(refused) => self.not_started(&refused),
            Ok(child) => {
                Box::pin(run_opened_attempt(OpenedAttempt {
                    shared: &self.shared,
                    active: &self.active,
                    spec: &self.spec,
                    cancellation: &self.cancellation,
                    launch: &self.launch,
                    child,
                    turn: &turn,
                }))
                .await
            }
        };
        drop(time_limits);
        turn.finish();
        self.working_time += started.elapsed();
        self.report_health(&end, started_at);
        AttemptResult::Ended(end)
    }

    fn time_limits(&self, turn: &Arc<WorkingTurn>) -> TimeLimits {
        let mut limits = TimeLimits::new(Arc::clone(turn), Arc::clone(&self.timeout_hit));
        let seconds = self.spec.timeout_secs;
        if seconds > 0 {
            let worked = self.clock.worked().saturating_sub(self.clock_at_start);
            let left = Duration::from_secs(seconds).saturating_sub(worked);
            limits.end_assignment_after(
                self.clock.time_used_up(left),
                format!("timed out after {seconds} seconds"),
            );
        }
        limits.end_assignment_after_silence();
        limits
    }

    fn report_health(&self, end: &AttemptEnd, started: SystemTime) {
        let slots = &self.active.config.slots;
        let agent = self.launch.counted_agent();
        match &end.result {
            Ok(_) => slots.report_success(agent, started),
            Err(_) if end.cancelled || self.cancellation.is_cancelled() => {}
            Err(failure) => slots.report_failure(agent, failure.clone()),
        }
    }

    async fn better_candidate_by_now(&self) -> Option<(AssignmentLaunch, Failure)> {
        if self.active.is_research_run() || self.cancellation.is_cancelled() {
            return None;
        }
        let slots = &self.active.config.slots;
        let rest = slots
            .availability_of(self.launch.counted_agent())
            .await
            .rest?;
        let step = step_after_failure(
            &self.active,
            &self.launch,
            &rest.failure,
            self.worked_here(),
            &self.failures_in_vain,
        )
        .await;
        match step {
            NextStep::MoveTo(launch) => Some((launch, rest.failure)),
            NextStep::Wait | NextStep::Report => None,
        }
    }

    async fn next_step(&self, failure: &Failure, worked: bool) -> NextStep<AssignmentLaunch> {
        if self.active.is_research_run() {
            return NextStep::Report;
        }
        let worked_for = if worked {
            self.worked_here()
        } else {
            Duration::ZERO
        };
        step_after_failure(
            &self.active,
            &self.launch,
            failure,
            worked_for,
            &self.failures_in_vain,
        )
        .await
    }

    fn worked_here(&self) -> Duration {
        self.clock.worked().saturating_sub(self.clock_at_arrival)
    }

    async fn hand_over(&mut self, failure: &Failure) -> anyhow::Result<()> {
        await_delivery(&self.active.sender).await;
        let config = &self.active.config;
        let record = config
            .store
            .load_subagent_assignment(&config.logical_session_id, &self.spec.handle)
            .await?;
        let Some(mut record) = record else {
            return Ok(());
        };
        record.attempt = record.attempt.saturating_add(1);
        STATUS_FAILED.clone_into(&mut record.status);
        record.failure_kind = Some(failure.kind.as_str().to_owned());
        record.last_summary = Some(failure.detail.clone());
        if self.spec.resume_record.is_none() {
            self.spec.task = resume_default_guidance()?;
        }
        self.spec.resume_record = Some(record);
        Ok(())
    }

    async fn stay(&mut self, failure: &Failure) {
        self.save_place().await;
        if failure.kind == FailureKind::HarnessLost {
            let reason = self.reason_for_people(failure);
            self.tell(&t!(WORKER_TRIES_AGAIN, reason = reason)).await;
        }
    }

    async fn move_to(&mut self, launch: AssignmentLaunch, failure: &Failure) {
        let reason = self.reason_for_people(failure);
        let previous = std::mem::replace(&mut self.launch, launch);
        self.log_move(&previous, failure);
        self.clock_at_arrival = self.clock.worked();
        self.moved_from = Some(format!("{}: {}", previous.candidate, failure.kind.as_str()));
        self.save_place().await;
        self.tell(&t!(
            WORKER_MOVED,
            candidate = self.launch.candidate,
            reason = reason
        ))
        .await;
    }

    fn reason_for_people(&self, failure: &Failure) -> String {
        failure
            .sentence(&self.launch.candidate)
            .unwrap_or_else(|| failure.reason())
    }

    fn log_move(&self, previous: &AssignmentLaunch, failure: &Failure) {
        let details = [
            ("handle", json!(self.spec.handle)),
            ("candidate", json!(previous.candidate)),
            ("moved_to", json!(self.launch.candidate)),
        ]
        .into_iter()
        .chain(failure.log_details())
        .collect();
        crate::diagnostics::log_error(
            "orchestration",
            "worker_moved",
            format!(
                "worker '{}' moved to {}",
                self.spec.worker, self.launch.candidate
            ),
            &crate::diagnostics::LogFields::new()
                .session(self.active.config.logical_session_id.clone())
                .worker(self.spec.worker.clone())
                .harness(previous.harness_id.clone())
                .details(details)
                .contents(json!({"reason": failure.detail})),
        );
    }

    async fn tell(&self, notice: &str) {
        let opening = opening_projection(&self.active, &self.spec, &self.launch);
        publish_notice(&self.active, &opening, "warning", notice).await;
    }

    async fn save_place(&self) {
        let opening = opening_projection(&self.active, &self.spec, &self.launch);
        self.shared
            .continue_assignment(
                &self.spec.handle,
                self.launch.shown_candidate(),
                opening.meta,
            )
            .await;
        let place = AssignmentPlace {
            harness_id: self.launch.harness_id.clone(),
            model_id: self.launch.model_id.clone(),
            effort: self.launch.effort.clone(),
            candidate: self.launch.candidate.clone(),
        };
        let store = &self.active.config.store;
        if let Err(error) = store
            .continue_subagent_assignment(&self.spec.handle, place)
            .await
        {
            crate::diagnostics::log_error(
                "orchestration",
                "worker_place_persist_failed",
                format!("{error:#}"),
                &crate::diagnostics::LogFields::new().worker(self.spec.worker.clone()),
            );
        }
    }

    async fn enter_again(&self) -> Option<SlotPlace> {
        let slots = &self.active.config.slots;
        let (ticket, queued) = slots.enter(self.launch.counted_agent()).await.ok()?;
        Some(SlotPlace { ticket, queued })
    }

    fn not_started(&self, refused: &StartupFailure) -> AttemptEnd {
        AttemptEnd {
            result: Err(failure_of(&refused.error)),
            refused_to_start: true,
            cancelled: refused.cancelled,
            model_id: self.launch.model_id.clone(),
            effort: self.launch.effort.clone(),
            native_session_id: None,
        }
    }

    async fn finish(self, end: AttemptEnd) {
        self.shared.close_follow_up(&self.spec.handle).await;
        let worker = self.spec.worker.as_str();
        let timed_out = self.timeout_hit.get();
        let cancelled = timed_out.is_none() && (end.cancelled || self.cancellation.is_cancelled());
        let (status, failure, report) = match (timed_out, end.result) {
            (Some(report), _) => (
                AssignmentOutcomeStatus::Failed,
                Some(Failure::new(FailureKind::TimedOut, report.as_str())),
                report.clone(),
            ),
            (None, _) if cancelled => {
                let report = cancelled_report(worker, self.cancellation.origin());
                let failure = Failure::new(FailureKind::Cancelled, report.as_str());
                (AssignmentOutcomeStatus::Cancelled, Some(failure), report)
            }
            (None, Ok(report)) => (AssignmentOutcomeStatus::Done, None, report),
            (None, Err(failure)) => {
                let report = if end.refused_to_start {
                    format!("failed to start: {failure}")
                } else {
                    failure.to_string()
                };
                (AssignmentOutcomeStatus::Failed, Some(failure), report)
            }
        };
        let elapsed_ms = self.working_time.as_millis().min(u128::from(u64::MAX)) as u64;
        finalize_assignment(AssignmentFinish {
            shared: &self.shared,
            active: &self.active,
            worker,
            spawn_seq: self.spec.spawn_seq,
            projection_id: &self.spec.handle,
            launch: &self.launch,
            model_id: end.model_id.as_deref(),
            effort: end.effort.as_deref(),
            native_session_id: end.native_session_id.as_deref(),
            cancellation: &self.cancellation,
            elapsed_ms,
            status,
            failure,
            report,
            moved_from: self.moved_from.as_deref(),
        })
        .await;
    }
}
