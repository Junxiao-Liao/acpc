use super::{ActiveContext, AssignmentLaunch, SubagentAssignmentRecord};
use crate::orchestration::policy::{CandidateProblem, candidate_problem};
use crate::registry::{TierCandidate, candidate_that_ran};
use crate::tier_preferences::resolve_candidate;

pub(crate) async fn resolve_downstream_assignment(
    active: &ActiveContext,
    requested: Option<&str>,
    resumed: Option<&SubagentAssignmentRecord>,
) -> Result<AssignmentLaunch, String> {
    let setup = &active.config.active;
    let tier = setup.tier_below(active.tier);
    let candidates = setup.candidates(tier);
    let candidate = choose_candidate(candidates, requested, resumed).map_err(|problem| {
        candidate_problem(&problem, candidates).unwrap_or_else(|error| format!("{error:#}"))
    })?;
    let harness = active
        .config
        .registry
        .harness(&candidate.harness_id)
        .map_err(|error| format!("{error:#}"))?;
    let resolved = resolve_candidate(&active.config.store, harness, candidate).await;
    Ok(AssignmentLaunch {
        harness_id: candidate.harness_id.clone(),
        model_id: resolved.model_id,
        effort: resolved.effort,
        tier,
        candidate: (!setup.candidates_to_choose_from(tier).is_empty()).then(|| candidate.name()),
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
        (None, _, Some(record)) => candidate_that_ran(
            candidates,
            &record.harness_id,
            record.model_id.as_deref(),
            record.effort.as_deref(),
        )
        .ok_or(CandidateProblem::Gone {
            handle: &record.handle,
        }),
        (None, _, None) => Err(CandidateProblem::Missing),
    }
}
