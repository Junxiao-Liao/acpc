use super::{ActiveContext, AssignmentLaunch, Duration, SubagentAssignmentRecord};
use crate::orchestration::concurrency::{Availability, CoolingDown};
use crate::orchestration::policy::{
    CandidateProblem, OfferedCandidate, candidate_problem, cooling_down_note,
};
use crate::registry::{TierCandidate, candidate_that_ran};
use crate::tier_preferences::resolve_candidate;

pub(crate) struct ResolvedLaunch {
    pub launch: AssignmentLaunch,
    pub note: Option<String>,
}

struct CandidateNow<'a> {
    candidate: &'a TierCandidate,
    launch: AssignmentLaunch,
    availability: Availability,
}

impl CandidateNow<'_> {
    fn cooling_down(&self) -> Option<&CoolingDown> {
        self.availability.cooling_down.as_ref()
    }

    fn unavailable_for(&self) -> Duration {
        self.cooling_down()
            .map_or(Duration::ZERO, |cooling_down| cooling_down.left)
    }
}

pub(crate) async fn resolve_downstream_assignment(
    active: &ActiveContext,
    requested: Option<&str>,
    resumed: Option<&SubagentAssignmentRecord>,
) -> Result<ResolvedLaunch, String> {
    let setup = &active.config.active;
    let candidates = setup.candidates(setup.tier_below(active.tier));
    match choose_candidate(candidates, requested, resumed) {
        Ok(chosen) => launch_available(active, candidates, chosen)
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
    candidates: &[TierCandidate],
    chosen: &TierCandidate,
) -> anyhow::Result<ResolvedLaunch> {
    let launch = launch_of(active, chosen).await?;
    let slots = &active.config.slots;
    let availability = slots.availability_of(launch.counted_agent()).await;
    let Some(cooling_down) = availability.cooling_down else {
        return Ok(ResolvedLaunch { launch, note: None });
    };
    let replacement = candidates_now(active, candidates)
        .await
        .into_iter()
        .filter(|other| other.candidate != chosen && other.unavailable_for() < cooling_down.left)
        .min_by_key(|other| {
            (
                other.unavailable_for(),
                other.candidate.intelligence.abs_diff(chosen.intelligence),
            )
        });
    let name = replacement.as_ref().map(|other| other.candidate.name());
    let mut notes = vec![cooling_down_note(
        &chosen.name(),
        name.as_deref(),
        &cooling_down,
    )?];
    if let Some((name, cooling_down)) = name
        .as_deref()
        .zip(replacement.as_ref().and_then(CandidateNow::cooling_down))
    {
        notes.push(cooling_down_note(name, None, cooling_down)?);
    }
    Ok(ResolvedLaunch {
        launch: replacement.map_or(launch, |other| other.launch),
        note: Some(notes.join(" ")),
    })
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
