use std::cmp::Reverse;

use super::DelegationChannel;
use crate::prompts;
use crate::registry::{ConcurrencyLimit, TierCandidate};

pub(crate) enum CandidateProblem<'a> {
    Missing,
    Unknown { candidate: &'a str },
    Gone { handle: &'a str },
}

pub(crate) struct OfferedCandidate {
    pub name: String,
    pub intelligence: u8,
    pub free_slots: Option<u32>,
}

impl From<&TierCandidate> for OfferedCandidate {
    fn from(candidate: &TierCandidate) -> Self {
        Self {
            name: candidate.name(),
            intelligence: candidate.intelligence,
            free_slots: None,
        }
    }
}

pub(crate) fn candidate_problem(
    problem: &CandidateProblem<'_>,
    candidates: &[OfferedCandidate],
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
    let offered: Vec<_> = candidates.iter().map(OfferedCandidate::from).collect();
    prompts::render(
        "delegation/choose_candidate.md",
        prompts::CHOOSE_CANDIDATE,
        &[
            ("argument", argument.trim_end()),
            ("candidates", &candidate_list(&offered)?),
        ],
    )
}

pub(crate) fn queue_note(
    full_limits: &[ConcurrencyLimit],
    candidates: &[OfferedCandidate],
) -> anyhow::Result<String> {
    let limits: Vec<String> = full_limits
        .iter()
        .map(|limit| {
            let scope = TierCandidate::new(limit.harness_id.clone())
                .with_model(limit.model_id.clone())
                .name();
            render_line(
                "delegation/queue_limit.md",
                prompts::QUEUE_LIMIT,
                &[
                    ("scope", &scope),
                    ("max", &limit.max_concurrent.to_string()),
                ],
            )
        })
        .collect::<anyhow::Result<_>>()?;
    let free: Vec<&str> = candidates
        .iter()
        .filter(|candidate| candidate.free_slots != Some(0))
        .map(|candidate| candidate.name.as_str())
        .collect();
    let queued = render_line(
        "delegation/queued.md",
        prompts::QUEUED,
        &[("limits", &limits.join(", "))],
    )?;
    if free.is_empty() {
        return Ok(queued);
    }
    let alternatives = render_line(
        "delegation/queued_alternatives.md",
        prompts::QUEUED_ALTERNATIVES,
        &[("candidates", &free.join(", "))],
    )?;
    Ok(format!("{queued} {alternatives}"))
}

fn candidate_list(candidates: &[OfferedCandidate]) -> anyhow::Result<String> {
    let mut smartest_first: Vec<&OfferedCandidate> = candidates.iter().collect();
    smartest_first.sort_by_key(|candidate| Reverse(candidate.intelligence));
    let lines: Vec<String> = smartest_first
        .into_iter()
        .map(|candidate| {
            let intelligence = candidate.intelligence.to_string();
            match candidate.free_slots {
                None => render_line(
                    "delegation/candidate_line.md",
                    prompts::CANDIDATE_LINE,
                    &[("name", &candidate.name), ("intelligence", &intelligence)],
                ),
                Some(free) => render_line(
                    "delegation/candidate_line_with_slots.md",
                    prompts::CANDIDATE_LINE_WITH_SLOTS,
                    &[
                        ("name", &candidate.name),
                        ("intelligence", &intelligence),
                        ("free", &free.to_string()),
                    ],
                ),
            }
        })
        .collect::<anyhow::Result<_>>()?;
    Ok(lines.join("\n"))
}

fn render_line(
    source: &'static str,
    template: &str,
    values: &[(&str, &str)],
) -> anyhow::Result<String> {
    prompts::render(source, template, values).map(|text| text.trim_end().to_owned())
}
