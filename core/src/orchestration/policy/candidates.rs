use std::cmp::Reverse;

use super::DelegationChannel;
use crate::prompts;
use crate::registry::TierCandidate;

pub(crate) enum CandidateProblem<'a> {
    Missing,
    Unknown { candidate: &'a str },
    Gone { handle: &'a str },
}

pub(crate) fn candidate_problem(
    problem: &CandidateProblem<'_>,
    candidates: &[TierCandidate],
) -> anyhow::Result<String> {
    let listed = candidate_list(candidates)?;
    let text = match problem {
        CandidateProblem::Missing => prompts::render(
            "delegation/candidate_missing.md",
            prompts::CANDIDATE_MISSING,
            &[("candidates", &listed)],
        ),
        CandidateProblem::Unknown { candidate } => prompts::render(
            "delegation/candidate_unknown.md",
            prompts::CANDIDATE_UNKNOWN,
            &[("candidate", candidate), ("candidates", &listed)],
        ),
        CandidateProblem::Gone { handle } => prompts::render(
            "delegation/candidate_gone.md",
            prompts::CANDIDATE_GONE,
            &[("handle", handle), ("candidates", &listed)],
        ),
    }?;
    Ok(text.trim_end().to_owned())
}

pub(super) fn choose_candidate_rule(
    candidates: &[TierCandidate],
    channel: DelegationChannel,
) -> anyhow::Result<String> {
    let (source, template) = match channel {
        DelegationChannel::Mcp => (
            "delegation/candidate_argument_mcp.md",
            prompts::CANDIDATE_ARGUMENT_MCP,
        ),
        DelegationChannel::Ipc => (
            "delegation/candidate_argument_ipc.md",
            prompts::CANDIDATE_ARGUMENT_IPC,
        ),
        DelegationChannel::Fallback => (
            "delegation/candidate_argument_fallback.md",
            prompts::CANDIDATE_ARGUMENT_FALLBACK,
        ),
    };
    let argument = prompts::render_static(source, template)?;
    prompts::render(
        "delegation/choose_candidate.md",
        prompts::CHOOSE_CANDIDATE,
        &[
            ("argument", argument.trim_end()),
            ("candidates", &candidate_list(candidates)?),
        ],
    )
}

fn candidate_list(candidates: &[TierCandidate]) -> anyhow::Result<String> {
    let mut smartest_first: Vec<&TierCandidate> = candidates.iter().collect();
    smartest_first.sort_by_key(|candidate| Reverse(candidate.intelligence_rank));
    let lines: String = smartest_first
        .into_iter()
        .map(|candidate| {
            prompts::render(
                "delegation/candidate_line.md",
                prompts::CANDIDATE_LINE,
                &[
                    ("name", &candidate.name()),
                    ("rank", &candidate.intelligence_rank.to_string()),
                ],
            )
        })
        .collect::<anyhow::Result<_>>()?;
    Ok(lines.trim_end().to_owned())
}
