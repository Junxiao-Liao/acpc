use std::collections::BTreeMap;
use std::time::SystemTime;

use acpc_protocol::orchestration::FailureKind;

use super::{ActiveContext, AssignmentLaunch, Duration, SubagentAssignmentRecord};
use crate::failure::{FailedAttempt, Failure, NextStep, OtherCandidate, next_step};
use crate::orchestration::concurrency::{Availability, Rest};
use crate::orchestration::policy::{
    CandidateProblem, OfferedCandidate, candidate_problem, rest_note,
};
use crate::registry::{TierCandidate, candidate_that_ran};
use crate::tier_preferences::resolve_candidate;

const TRIES_IN_VAIN: u32 = 2;

#[derive(Default)]
pub(super) struct FailuresInVain {
    of_candidates: BTreeMap<String, u32>,
    crashes_of_harnesses: BTreeMap<String, u32>,
}

impl FailuresInVain {
    pub(super) fn record(
        &mut self,
        launch: &AssignmentLaunch,
        kind: FailureKind,
        finished_tools: bool,
    ) {
        let count = self
            .of_candidates
            .entry(launch.candidate.clone())
            .or_default();
        *count = if finished_tools { 1 } else { *count + 1 };
        if kind == FailureKind::HarnessLost {
            *self
                .crashes_of_harnesses
                .entry(launch.harness_id.clone())
                .or_default() += 1;
        }
    }

    fn may_use(&self, launch: &AssignmentLaunch) -> bool {
        let has_tries_left = |count: Option<&u32>| count.is_none_or(|count| *count < TRIES_IN_VAIN);
        has_tries_left(self.of_candidates.get(&launch.candidate))
            && has_tries_left(self.crashes_of_harnesses.get(&launch.harness_id))
    }
}

pub(crate) struct ResolvedLaunch {
    pub launch: AssignmentLaunch,
    pub note: Option<String>,
}

struct CandidateNow<'a> {
    candidate: &'a TierCandidate,
    launch: AssignmentLaunch,
    availability: Availability,
}

pub(crate) async fn resolve_downstream_assignment(
    active: &ActiveContext,
    requested: Option<&str>,
    resumed: Option<&SubagentAssignmentRecord>,
) -> Result<ResolvedLaunch, String> {
    let setup = &active.config.active;
    let candidates = setup.candidates(setup.tier_below(active.tier));
    match choose_candidate(candidates, requested, resumed) {
        Ok(chosen) => launch_available(active, chosen)
            .await
            .map_err(|error| format!("{error:#}")),
        Err(problem) => {
            let offered = offer(active, candidates).await;
            Err(candidate_problem(&problem, &offered).unwrap_or_else(|error| format!("{error:#}")))
        }
    }
}

async fn launch_available(
    active: &ActiveContext,
    chosen: &TierCandidate,
) -> anyhow::Result<ResolvedLaunch> {
    let launch = launch_of(active, chosen).await?;
    let slots = &active.config.slots;
    let availability = slots.availability_of(launch.counted_agent()).await;
    let Some(rest) = availability.rest else {
        return Ok(ResolvedLaunch { launch, note: None });
    };
    let step = step_after_failure(
        active,
        &launch,
        &rest.failure,
        Duration::ZERO,
        &FailuresInVain::default(),
    )
    .await;
    let replacement = match step {
        NextStep::MoveTo(replacement) => Some(replacement),
        NextStep::Wait | NextStep::Report => None,
    };
    let replacement_rest = match &replacement {
        Some(replacement) => {
            slots
                .availability_of(replacement.counted_agent())
                .await
                .rest
        }
        None => None,
    };
    let name = replacement.as_ref().map(|other| other.candidate.clone());
    let mut notes = vec![rest_note(&chosen.name(), name.as_deref(), &rest)?];
    if let Some((name, rest)) = name.as_deref().zip(replacement_rest.as_ref()) {
        notes.push(rest_note(name, None, rest)?);
    }
    Ok(ResolvedLaunch {
        launch: replacement.unwrap_or(launch),
        note: Some(notes.join(" ")),
    })
}

pub(super) async fn step_after_failure(
    active: &ActiveContext,
    current: &AssignmentLaunch,
    failure: &Failure,
    worked_for: Duration,
    failures_in_vain: &FailuresInVain,
) -> NextStep<AssignmentLaunch> {
    let setup = &active.config.active;
    let candidates = candidates_now(active, setup.candidates(current.tier)).await;
    let now = SystemTime::now();
    let mut intelligence = None;
    let mut free_again = failure.retry_at.unwrap_or(now);
    let mut others = Vec::with_capacity(candidates.len());
    for other in candidates {
        let rest = other.availability.rest;
        if other.launch.candidate == current.candidate {
            intelligence = Some(other.candidate.intelligence);
            free_again = rest.map_or(free_again, |rest| rest.until);
        } else if failures_in_vain.may_use(&other.launch)
            && rest.as_ref().is_none_or(Rest::passes_by_itself)
        {
            others.push((other.candidate.intelligence, rest, other.launch));
        }
    }
    let attempt = FailedAttempt {
        kind: failure.kind,
        free_again,
        worked_for,
        may_try_again: failures_in_vain.may_use(current),
        longest_wait: longest_wait(active),
    };
    let others = others
        .into_iter()
        .map(|(other_intelligence, rest, launch)| OtherCandidate {
            candidate: launch,
            rests_until: rest.map(|rest| rest.until),
            distance_in_intelligence: intelligence
                .map_or(0, |own: u8| own.abs_diff(other_intelligence)),
        });
    next_step(&attempt, others, now)
}

pub(super) fn longest_wait(active: &ActiveContext) -> Option<Duration> {
    active
        .led_research()
        .map(|research| Duration::from_secs(research.seconds_left_for_new_work()))
}

pub(crate) async fn offered_candidates(active: &ActiveContext) -> Vec<OfferedCandidate> {
    let setup = &active.config.active;
    offer(
        active,
        setup.candidates_to_choose_from(setup.tier_below(active.tier)),
    )
    .await
}

async fn offer(active: &ActiveContext, candidates: &[TierCandidate]) -> Vec<OfferedCandidate> {
    candidates_now(active, candidates)
        .await
        .into_iter()
        .map(|now| OfferedCandidate::from(now.candidate).with_availability(now.availability))
        .collect()
}

async fn candidates_now<'a>(
    active: &ActiveContext,
    candidates: &'a [TierCandidate],
) -> Vec<CandidateNow<'a>> {
    let mut launches = Vec::with_capacity(candidates.len());
    for candidate in candidates {
        if let Ok(launch) = launch_of(active, candidate).await {
            launches.push((candidate, launch));
        }
    }
    let agents = launches
        .iter()
        .map(|(_, launch)| launch.counted_agent())
        .collect();
    let availability = active.config.slots.availability(agents).await;
    launches
        .into_iter()
        .zip(availability)
        .map(|((candidate, launch), availability)| CandidateNow {
            candidate,
            launch,
            availability,
        })
        .collect()
}

pub(crate) async fn launch_of(
    active: &ActiveContext,
    candidate: &TierCandidate,
) -> anyhow::Result<AssignmentLaunch> {
    let setup = &active.config.active;
    let tier = setup.tier_below(active.tier);
    let harness = active.config.registry.harness(&candidate.harness_id)?;
    let resolved = resolve_candidate(&active.config.store, harness, candidate).await;
    Ok(AssignmentLaunch {
        harness_id: candidate.harness_id.clone(),
        model_id: resolved.model_id,
        effort: resolved.effort,
        tier,
        candidate: candidate.name(),
        several_candidates: !setup.candidates_to_choose_from(tier).is_empty(),
    })
}

fn choose_candidate<'a, 'b>(
    candidates: &'a [TierCandidate],
    requested: Option<&'b str>,
    resumed: Option<&'b SubagentAssignmentRecord>,
) -> Result<&'a TierCandidate, CandidateProblem<'b>> {
    match (requested.map(str::trim), candidates, resumed) {
        (Some(name), ..) => candidates
            .iter()
            .find(|candidate| candidate.name() == name)
            .ok_or(CandidateProblem::Unknown { candidate: name }),
        (None, [sole], _) => Ok(sole),
        (None, _, Some(record)) => {
            let candidate = match record.candidate.as_deref() {
                Some(name) => candidates.iter().find(|candidate| candidate.name() == name),
                None => candidate_that_ran(
                    candidates,
                    &record.harness_id,
                    record.model_id.as_deref(),
                    record.effort.as_deref(),
                ),
            };
            candidate.ok_or(CandidateProblem::Gone {
                handle: &record.handle,
            })
        }
        (None, _, None) => Err(CandidateProblem::Missing),
    }
}
