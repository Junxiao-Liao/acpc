use super::DelegationChannel;
use crate::orchestration::concurrency::{Availability, CoolingDown};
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
    pub cooling_down_secs: Option<u64>,
    pub unhealthy_reason: Option<String>,
    pub note: Option<String>,
}

impl From<&TierCandidate> for OfferedCandidate {
    fn from(candidate: &TierCandidate) -> Self {
        Self {
            name: candidate.name(),
            intelligence: candidate.intelligence,
            free_slots: None,
            cooling_down_secs: None,
            unhealthy_reason: None,
            note: candidate.note.clone(),
        }
    }
}

impl OfferedCandidate {
    pub(crate) fn with_availability(self, availability: Availability) -> Self {
        let cooling_down = availability.cooling_down;
        Self {
            free_slots: availability.free_slots,
            cooling_down_secs: cooling_down.as_ref().map(CoolingDown::seconds_left),
            unhealthy_reason: cooling_down.map(|cooling_down| cooling_down.reason),
            ..self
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

pub(crate) fn choose_candidate_rule(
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
    let rule = prompts::render(
        "delegation/choose_candidate.md",
        prompts::CHOOSE_CANDIDATE,
        &[
            ("argument", argument.trim_end()),
            ("candidates", &candidate_list(&offered)?),
        ],
    )?;
    if offered.iter().all(|candidate| candidate.note.is_none()) {
        return Ok(rule);
    }
    let notes = prompts::render_static("delegation/candidate_notes.md", prompts::CANDIDATE_NOTES)?;
    Ok(format!("{}\n{}", rule.trim_end(), notes.trim_end()))
}

pub(crate) fn sole_candidate_note(note: &str) -> anyhow::Result<String> {
    prompts::render(
        "delegation/sole_candidate_note.md",
        prompts::SOLE_CANDIDATE_NOTE,
        &[("note", note)],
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
    let free: Vec<&str> = least_intelligent_first(candidates, |offered| offered.intelligence)
        .into_iter()
        .filter(|candidate| {
            candidate.free_slots != Some(0) && candidate.cooling_down_secs.is_none()
        })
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

pub(crate) fn cooling_down_note(
    candidate: &str,
    replacement: Option<&str>,
    cooling_down: &CoolingDown,
) -> anyhow::Result<String> {
    let (source, template) = match replacement {
        Some(_) => (
            "delegation/candidate_replaced.md",
            prompts::CANDIDATE_REPLACED,
        ),
        None if cooling_down.passes_by_itself => {
            ("delegation/candidate_waits.md", prompts::CANDIDATE_WAITS)
        }
        None => (
            "delegation/candidate_tried_anyway.md",
            prompts::CANDIDATE_TRIED_ANYWAY,
        ),
    };
    render_line(
        source,
        template,
        &[
            ("candidate", candidate),
            ("replacement", replacement.unwrap_or_default()),
            ("seconds", &cooling_down.seconds_left().to_string()),
            ("reason", &cooling_down.reason),
        ],
    )
}

pub(crate) fn least_intelligent_first<Candidate>(
    candidates: &[Candidate],
    intelligence: impl Fn(&Candidate) -> u8,
) -> Vec<&Candidate> {
    let mut sorted: Vec<&Candidate> = candidates.iter().collect();
    sorted.sort_by_key(|candidate| intelligence(candidate));
    sorted
}

fn candidate_list(candidates: &[OfferedCandidate]) -> anyhow::Result<String> {
    let lines: Vec<String> = least_intelligent_first(candidates, |offered| offered.intelligence)
        .into_iter()
        .map(|candidate| {
            let intelligence = candidate.intelligence.to_string();
            let line = match candidate.free_slots {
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
            }?;
            let line = match &candidate.note {
                None => line,
                Some(note) => render_line(
                    "delegation/candidate_line_note.md",
                    prompts::CANDIDATE_LINE_NOTE,
                    &[("line", &line), ("note", note)],
                )?,
            };
            match (candidate.cooling_down_secs, &candidate.unhealthy_reason) {
                (Some(seconds), Some(reason)) => render_line(
                    "delegation/candidate_line_cooling_down.md",
                    prompts::CANDIDATE_LINE_COOLING_DOWN,
                    &[
                        ("line", &line),
                        ("seconds", &seconds.to_string()),
                        ("reason", reason),
                    ],
                ),
                _ => Ok(line),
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
