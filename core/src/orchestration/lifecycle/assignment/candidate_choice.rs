use super::{ActiveContext, AssignmentLaunch, SubagentAssignmentRecord};
use crate::orchestration::policy::{CandidateProblem, OfferedCandidate, candidate_problem};
use crate::registry::{TierCandidate, candidate_that_ran};
use crate::tier_preferences::resolve_candidate;

pub(crate) async fn resolve_downstream_assignment(
    active: &ActiveContext,
    requested: Option<&str>,
    resumed: Option<&SubagentAssignmentRecord>,
) -> Result<AssignmentLaunch, String> {
    let setup = &active.config.active;
    let candidates = setup.candidates(setup.tier_below(active.tier));
    match choose_candidate(candidates, requested, resumed) {
        Ok(candidate) => launch_of(active, candidate)
            .await
            .map_err(|error| format!("{error:#}")),
        Err(problem) => {
            let offered = offer(active, candidates).await;
            Err(candidate_problem(&problem, &offered).unwrap_or_else(|error| format!("{error:#}")))
        }
    }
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
    let mut offered = Vec::with_capacity(candidates.len());
    let mut agents = Vec::with_capacity(candidates.len());
    for candidate in candidates {
        if let Ok(launch) = launch_of(active, candidate).await {
            agents.push(launch.counted_agent());
            offered.push(OfferedCandidate::from(candidate));
        }
    }
    let free_slots = active.config.slots.free_slots(agents).await;
    offered
        .into_iter()
        .zip(free_slots)
        .map(|(candidate, free_slots)| OfferedCandidate {
            free_slots,
            ..candidate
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
