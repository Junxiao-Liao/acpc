use std::borrow::Cow;
use std::path::Path;
use std::sync::Arc;

use acpc_protocol::events::Event;
use acpc_protocol::orchestration::{
    AssignmentOutcomeStatus, ResearchEndReason, ResearchPart, ResearchRequest, ResearchUpdate,
    SubagentFailureClass, SubagentOutcome, Tier,
};
use rust_i18n::t;
use serde_json::json;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::RESEARCH_SCOPE;
use super::added_text::take_from_queue;
use super::conversation::REPORT_MESSAGE_PREFIX;
use super::earlier_run::EarlierRun;
use super::limits::{ResearchLimits, ResearchTeam};
use super::report::WrittenReport;
use super::seat::ResearchHandle;
use super::state::{ResearchProgress, ResearchState};
use super::strings::{NO_PAGE_READ, RUN_FAILED};
use crate::approvals::{DecisionBroker, HeadlessPosture};
use crate::local_events::LocalEventStore;
use crate::orchestration::concurrency::AgentSlots;
use crate::orchestration::concurrency::SignsOfLife;
use crate::orchestration::control::{
    AssignmentLaunch, ControlShared, RuntimeOrchestration, SubagentControl,
};
use crate::orchestration::driver::{TurnUpdates, projection_channel, runtime_orchestration};
use crate::orchestration::operations::{PreparedAssignment, start_assignments};
use crate::orchestration::projection::{OrchestrationUpdate, ProjectionSender};
use crate::orchestration::usage_rollup::UsageRollup;
use crate::orchestration::{AgentsElsewhere, OrchestrationConfig, registry_elsewhere};
use crate::registry::{ActiveOrchestration, DelegationPolicy, Registry, TierCandidate};
use crate::session::Session;
use crate::tier_preferences::resolve_candidate;
use crate::turn_queue::{Cancellation, CancellationOrigin, TurnOutcome, TurnQueue};

pub const LEAD_LABEL: &str = "research";
const REASON_LIMIT_BYTES: usize = 300;

pub struct ResearchTurn<'a> {
    pub registry: &'a Registry,
    pub store: &'a LocalEventStore,
    pub local_cwd: &'a Path,
    pub logical_session_id: Uuid,
    pub turn_id: Uuid,
    pub request: &'a ResearchRequest,
    pub question: &'a str,
    pub lead: TierCandidate,
    pub tiers: Option<ActiveOrchestration>,
    pub broker: Option<DecisionBroker>,
    pub cancellation: Cancellation,
    pub queue: Option<&'a TurnQueue>,
    pub elsewhere: Option<AgentsElsewhere>,
}

pub struct ResearchEnd {
    pub reason: ResearchEndReason,
    pub message: Option<String>,
    pub report: Option<String>,
}

pub fn turn_outcome(result: &anyhow::Result<ResearchEnd>) -> (TurnOutcome, Option<String>) {
    match result {
        Ok(end) => match end.reason {
            ResearchEndReason::Completed
            | ResearchEndReason::TimeLimit
            | ResearchEndReason::NoWebAccess => (TurnOutcome::Finished, None),
            ResearchEndReason::Stopped => (TurnOutcome::Cancelled, None),
            ResearchEndReason::Failed => (TurnOutcome::Failed, end.message.clone()),
        },
        Err(error) => (TurnOutcome::Failed, Some(format!("{error:#}"))),
    }
}

pub fn research_lead(session: &Session, harness_id: &str) -> TierCandidate {
    let controls = session.controls();
    let effort = controls
        .thought_level_option()
        .and_then(|option| option.current_value_str())
        .map(str::to_owned);
    TierCandidate {
        model_id: controls.current_model.clone(),
        effort,
        ..TierCandidate::new(harness_id.to_owned())
    }
}

pub fn agents_beside_lead(
    lead: &TierCandidate,
    tiers: Option<&ActiveOrchestration>,
) -> ActiveOrchestration {
    ActiveOrchestration {
        middle: Vec::new(),
        worker: tiers.map_or_else(|| vec![lead.clone()], |tiers| tiers.worker.clone()),
        delegation_policy: DelegationPolicy::Flexible,
    }
}

pub async fn run_research(
    turn: ResearchTurn<'_>,
    mut output: impl AsyncFnMut(Event) -> anyhow::Result<()>,
) -> anyhow::Result<ResearchEnd> {
    let earlier = turn.earlier_run().await?;
    let task = turn.task(&earlier)?;
    let _turn = match &turn.elsewhere {
        Some(agents) => {
            let my_turn = agents.turn_to_research();
            Some(tokio::select! {
                my_turn = my_turn => my_turn,
                _ = turn.cancellation.cancelled() => return turn.stopped_before_start(&mut output).await,
            })
        }
        None => None,
    };
    let (handle, inbox) = ResearchHandle::new(ResearchLimits::of(turn.request.depth, turn.team()));
    let (tx, receiver) = projection_channel();
    let cancellation = turn.cancellation.child();
    let sender = ProjectionSender {
        tx,
        broker: turn.broker.clone().map(|broker| match turn.elsewhere {
            Some(_) => broker.with_posture(only_reading_the_web()),
            None => broker.for_research(turn.turn_id),
        }),
        cancellation: cancellation.clone(),
        signs_of_life: SignsOfLife::new(),
    };
    let progress = ResearchProgress {
        sender: sender.clone(),
        session_id: turn.session_id(),
        turn_id: turn.turn_id,
    };
    let mut usage = UsageRollup::new(turn.scope());
    let mut updates = TurnUpdates::new(receiver, &mut usage);
    let state = ResearchState::new(handle.limits, Arc::clone(&handle.added_text), earlier);
    let research = updates.until_the_end_of(async {
        let lead = async {
            let outcome = Box::pin(lead_research(&turn, &handle, task, sender)).await;
            handle.run_over().await;
            outcome
        };
        tokio::join!(lead, state.follow(inbox, &progress))
    });
    let delivery = async {
        let mut failure = None;
        while let Some(updates) = updates.next().await {
            for OrchestrationUpdate { session_id, update } in updates {
                if failure.is_none()
                    && let Err(error) =
                        output(Event::OrchestrationUpdate { session_id, update }).await
                {
                    cancellation.cancel(CancellationOrigin::DeliveryOrStorageError);
                    failure = Some(error);
                }
            }
        }
        failure
    };
    let over = CancellationToken::new();
    let run = async {
        let ended = tokio::join!(research, delivery);
        over.cancel();
        ended
    };
    let taking_text = async {
        if let Some(queue) = turn.queue {
            take_from_queue(queue, turn.turn_id, &handle.added_text, &over).await;
        }
    };
    let (((outcome, state), failure), ()) = tokio::join!(run, taking_text);
    turn.store
        .settle_research_assignments(&turn.session_id())
        .await?;
    if let Some(error) = failure {
        return Err(error);
    }
    let ending = turn.ending(outcome, &state, &handle);
    turn.finish(ending, &state, &handle, &mut output).await
}

fn only_reading_the_web() -> HeadlessPosture {
    HeadlessPosture {
        allow_web: true,
        ..HeadlessPosture::default()
    }
}

struct Ending {
    reason: ResearchEndReason,
    message: Option<String>,
    report: Option<WrittenReport>,
}

impl ResearchTurn<'_> {
    fn session_id(&self) -> String {
        self.logical_session_id.to_string()
    }

    fn scope(&self) -> String {
        format!("{RESEARCH_SCOPE}{}", self.turn_id)
    }

    fn event(&self, part: ResearchPart) -> Event {
        let turn_id = self.turn_id;
        Event::OrchestrationUpdate {
            session_id: self.session_id(),
            update: ResearchUpdate { turn_id, part }.to_update(),
        }
    }

    async fn earlier_run(&self) -> anyhow::Result<EarlierRun> {
        match self.request.continues {
            Some(earlier) => EarlierRun::load(self.store, self.logical_session_id, earlier).await,
            None => Ok(EarlierRun::none(self.question)),
        }
    }

    fn task(&self, earlier: &EarlierRun) -> anyhow::Result<String> {
        if self.request.continues.is_some() {
            earlier.task(self.question)
        } else {
            Ok(self.question.to_owned())
        }
    }

    fn team(&self) -> ResearchTeam {
        match self.tiers {
            Some(_) => ResearchTeam::WithWorkers,
            None => ResearchTeam::OneAgent,
        }
    }

    fn registry(&self) -> Cow<'_, Registry> {
        match &self.elsewhere {
            Some(agents) => Cow::Owned(registry_elsewhere(agents.as_ref())),
            None => Cow::Borrowed(self.registry),
        }
    }

    async fn runtime(&self, research: &ResearchHandle) -> RuntimeOrchestration {
        let config = OrchestrationConfig {
            registry: &self.registry(),
            store: self.store,
            local_cwd: self.local_cwd,
            active: &agents_beside_lead(&self.lead, self.tiers.as_ref()),
        };
        let slots = AgentSlots::start(self.store.clone());
        RuntimeOrchestration {
            research: Some(research.clone()),
            elsewhere: self.elsewhere.clone(),
            ..runtime_orchestration(config, &self.session_id(), slots).await
        }
    }

    async fn lead_launch(&self) -> anyhow::Result<AssignmentLaunch> {
        let registry = self.registry();
        let harness = registry.harness(&self.lead.harness_id)?;
        let resolved = resolve_candidate(self.store, harness, &self.lead).await;
        Ok(AssignmentLaunch {
            harness_id: self.lead.harness_id.clone(),
            model_id: resolved.model_id,
            effort: resolved.effort,
            tier: Tier::Middle,
            candidate: self.lead.name(),
            several_candidates: false,
        })
    }

    fn ending(
        &self,
        outcome: anyhow::Result<SubagentOutcome>,
        state: &ResearchState,
        research: &ResearchHandle,
    ) -> Ending {
        let without_report = |reason, message| Ending {
            reason,
            message,
            report: None,
        };
        let stopped = self.cancellation.is_cancelled();
        if !stopped && let Some(reason) = &state.no_web_access {
            return without_report(ResearchEndReason::NoWebAccess, Some(reason.clone()));
        }
        let done = !stopped
            && matches!(&outcome, Ok(outcome) if outcome.status == AssignmentOutcomeStatus::Done);
        let nothing_read = state.passages.is_empty() && !state.seen.web_was_read();
        if done && nothing_read {
            let answer = state.final_answer.as_deref().map(str::trim);
            let sentence = answer
                .filter(|answer| {
                    !state.review.publishes_with_tool() && answer.len() <= REASON_LIMIT_BYTES
                })
                .map_or_else(|| t!(NO_PAGE_READ).to_string(), str::to_owned);
            return without_report(ResearchEndReason::NoWebAccess, Some(sentence));
        }
        let time_was_up = research.clock.worked() >= research.limits.end
            && matches!(
                &outcome,
                Ok(outcome) if outcome.failure_class == Some(SubagentFailureClass::Timeout)
            );
        let reason = if stopped {
            ResearchEndReason::Stopped
        } else if time_was_up {
            ResearchEndReason::TimeLimit
        } else {
            ResearchEndReason::Completed
        };
        match state.review.written(&state.passages) {
            Some(report) if !nothing_read => Ending {
                reason,
                message: None,
                report: Some(report),
            },
            _ if stopped || time_was_up => without_report(reason, None),
            _ => without_report(ResearchEndReason::Failed, Some(failure_reason(outcome))),
        }
    }

    async fn stopped_before_start(
        &self,
        output: &mut impl AsyncFnMut(Event) -> anyhow::Result<()>,
    ) -> anyhow::Result<ResearchEnd> {
        let reason = ResearchEndReason::Stopped;
        output(self.event(ResearchPart::End {
            reason,
            message: None,
            searches: 0,
            pages: 0,
            passages: 0,
            elapsed_ms: 0,
        }))
        .await?;
        Ok(ResearchEnd {
            reason,
            message: None,
            report: None,
        })
    }

    async fn finish(
        &self,
        ending: Ending,
        state: &ResearchState,
        research: &ResearchHandle,
        output: &mut impl AsyncFnMut(Event) -> anyhow::Result<()>,
    ) -> anyhow::Result<ResearchEnd> {
        let Ending {
            reason,
            message,
            report,
        } = ending;
        let report = match report {
            Some(report) => {
                let message_id = format!("{REPORT_MESSAGE_PREFIX}{}", self.turn_id);
                output(Event::AgentUpdate {
                    update: json!({
                        "sessionUpdate":"agent_message",
                        "messageId":message_id,
                        "content":{"type":"text","text":report.markdown},
                    }),
                })
                .await?;
                output(self.event(ResearchPart::Report {
                    title: report.title,
                    message_id,
                    citations: report.citations,
                    uncited_paragraphs: report.uncited_paragraphs,
                    checked_by: state.review.checked_by.clone(),
                }))
                .await?;
                Some(report.markdown)
            }
            None => None,
        };
        output(self.event(ResearchPart::End {
            reason,
            message: message.clone(),
            searches: state.seen.searches,
            pages: state.seen.pages,
            passages: state.passages.len(),
            elapsed_ms: u64::try_from(research.clock.worked().as_millis()).unwrap_or(u64::MAX),
        }))
        .await?;
        Ok(ResearchEnd {
            reason,
            message,
            report,
        })
    }
}

async fn lead_research(
    turn: &ResearchTurn<'_>,
    research: &ResearchHandle,
    task: String,
    sender: ProjectionSender,
) -> anyhow::Result<SubagentOutcome> {
    let launch = turn.lead_launch().await?;
    let task = PreparedAssignment::new(
        LEAD_LABEL.to_owned(),
        task,
        research.limits.end.as_secs(),
        launch,
    );
    let control = SubagentControl::new();
    control
        .activate(
            turn.runtime(research).await,
            turn.scope(),
            Tier::Lead,
            sender,
        )
        .await;
    let outcome = Box::pin(outcome_of_lead(&control.shared(), task)).await;
    control.deactivate().await;
    control.shutdown_children().await;
    outcome
}

async fn outcome_of_lead(
    control: &Arc<ControlShared>,
    task: PreparedAssignment,
) -> anyhow::Result<SubagentOutcome> {
    let active = control
        .state
        .lock()
        .await
        .active
        .clone()
        .ok_or_else(|| anyhow::anyhow!("the research run is not active"))?;
    let started = Box::pin(start_assignments(control, &active, vec![task]))
        .await
        .map_err(anyhow::Error::msg)?;
    let lead = started
        .delegated
        .first()
        .ok_or_else(|| anyhow::anyhow!("the research lead was not started"))?;
    Ok(control.outcome_of(&lead.handle).await)
}

fn failure_reason(outcome: anyhow::Result<SubagentOutcome>) -> String {
    let detail = outcome.map_or_else(|error| format!("{error:#}"), |outcome| outcome.report);
    let line = detail.lines().next().unwrap_or_default();
    let line = line
        .strip_prefix(&format!("worker '{LEAD_LABEL}' failed: "))
        .unwrap_or(line)
        .trim();
    let end = line.floor_char_boundary(REASON_LIMIT_BYTES);
    match line.get(..end) {
        Some(reason) if !reason.is_empty() => reason.to_owned(),
        _ => t!(RUN_FAILED).to_string(),
    }
}
