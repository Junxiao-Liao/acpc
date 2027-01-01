use acpc_protocol::orchestration::Tier;

use super::candidates::{choose_candidate_rule, sole_candidate_note};
use crate::orchestration::boards::board_argument_rule;
use crate::prompts;
use crate::registry::{ActiveOrchestration, DelegationPolicy};
use crate::turn_queue::CancellationOrigin;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DelegationChannel {
    Mcp,
    Ipc,
    Fallback,
}

pub(crate) fn role_prompt(
    tier: Tier,
    active: &ActiveOrchestration,
    channel: DelegationChannel,
    command: &str,
) -> anyhow::Result<String> {
    let (source, template) = match (tier, active.delegation_policy) {
        (Tier::Worker, _) => ("delegation/worker.md", prompts::WORKER),
        (Tier::Middle, DelegationPolicy::Coordinator) => (
            "delegation/middle_coordinator.md",
            prompts::MIDDLE_COORDINATOR,
        ),
        (Tier::Middle, DelegationPolicy::Flexible) => {
            ("delegation/middle_flexible.md", prompts::MIDDLE_FLEXIBLE)
        }
        (Tier::Lead, DelegationPolicy::Coordinator) => {
            ("delegation/lead_coordinator.md", prompts::LEAD_COORDINATOR)
        }
        (Tier::Lead, DelegationPolicy::Flexible) => {
            ("delegation/lead_flexible.md", prompts::LEAD_FLEXIBLE)
        }
    };
    if tier == Tier::Worker {
        return prompts::render_static(source, template);
    }
    let mut channel_rules = channel_instructions(channel, command)?;
    if tier == Tier::Lead
        && let Some(rule) = board_argument_rule(channel)?
    {
        channel_rules = format!("{}\n{rule}", channel_rules.trim_end());
    }
    let common_rules = common_delegation_rules()?;
    let role = prompts::render(
        source,
        template,
        &[
            ("common_rules", &common_rules),
            ("channel_rules", &channel_rules),
        ],
    )?;
    match active.candidates(active.tier_below(tier)) {
        [] => Ok(role),
        [sole] => match &sole.note {
            None => Ok(role),
            Some(note) => Ok(format!(
                "{}\n\n{}",
                role.trim_end(),
                sole_candidate_note(note)?.trim_end()
            )),
        },
        candidates => Ok(format!(
            "{}\n\n{}",
            role.trim_end(),
            choose_candidate_rule(candidates, channel)?.trim_end()
        )),
    }
}

pub(crate) fn common_delegation_rules() -> anyhow::Result<String> {
    prompts::render_static(
        "delegation/common_rules.md",
        prompts::COMMON_DELEGATION_RULES,
    )
}

pub(crate) fn channel_instructions(
    channel: DelegationChannel,
    command: &str,
) -> anyhow::Result<String> {
    match channel {
        DelegationChannel::Mcp => {
            prompts::render_static("delegation/channel_mcp.md", prompts::CHANNEL_MCP)
        }
        DelegationChannel::Ipc => prompts::render(
            "delegation/channel_ipc.md",
            prompts::CHANNEL_IPC,
            &[("command", command)],
        ),
        DelegationChannel::Fallback => {
            prompts::render_static("delegation/channel_fallback.md", prompts::CHANNEL_FALLBACK)
        }
    }
}

pub(crate) fn first_prompt(role: &str, task: &str) -> anyhow::Result<String> {
    let date = prompts::current_date();
    prompts::render(
        "delegation/first_prompt.md",
        prompts::FIRST_PROMPT,
        &[("role", role.trim_end()), ("date", &date), ("task", task)],
    )
}

pub(crate) fn resume_continuation(guidance: &str) -> anyhow::Result<String> {
    prompts::render(
        "delegation/resume_continuation.md",
        prompts::RESUME_CONTINUATION,
        &[("guidance", guidance)],
    )
}

pub(crate) fn resume_wrapped_task(context: &str, continuation: &str) -> anyhow::Result<String> {
    prompts::render(
        "delegation/resume_wrapped_task.md",
        prompts::RESUME_WRAPPED_TASK,
        &[("context", context), ("continuation", continuation)],
    )
}

pub(crate) fn resume_default_guidance() -> anyhow::Result<String> {
    prompts::render_static(
        "delegation/resume_default_guidance.md",
        prompts::RESUME_DEFAULT_GUIDANCE,
    )
    .map(|text| text.trim_end().to_owned())
}

pub(crate) fn resume_instruction(handle: &str) -> anyhow::Result<String> {
    prompts::render(
        "delegation/resume_instruction.md",
        prompts::RESUME_INSTRUCTION,
        &[("handle", handle)],
    )
    .map(|text| text.trim_end().to_owned())
}

pub(crate) fn cancelled_report(worker: &str, origin: CancellationOrigin) -> String {
    let (source, template) = match origin {
        CancellationOrigin::ExplicitTurnCancel => (
            "delegation/cancelled_with_turn.md",
            prompts::CANCELLED_WITH_TURN,
        ),
        CancellationOrigin::SteeringFallbackInterrupt => (
            "delegation/cancelled_by_message.md",
            prompts::CANCELLED_BY_MESSAGE,
        ),
        CancellationOrigin::DeliveryOrStorageError => (
            "delegation/cancelled_by_storage_error.md",
            prompts::CANCELLED_BY_STORAGE_ERROR,
        ),
        CancellationOrigin::ReviewEscalationStalled => (
            "delegation/cancelled_by_review.md",
            prompts::CANCELLED_BY_REVIEW,
        ),
        CancellationOrigin::ParentTurnEnded => (
            "delegation/cancelled_by_failed_parent.md",
            prompts::CANCELLED_BY_FAILED_PARENT,
        ),
        CancellationOrigin::SessionShutdown
        | CancellationOrigin::TimeoutOrWatchdog
        | CancellationOrigin::ExplicitSubagentCancel => {
            ("delegation/cancelled.md", prompts::CANCELLED)
        }
    };
    prompts::render(source, template, &[("worker", worker)]).map_or_else(
        |error| format!("{error:#}"),
        |text| text.trim_end().to_owned(),
    )
}

pub(crate) fn interrupted_report(
    terminal_report: &str,
    progress_snapshot: &str,
) -> anyhow::Result<String> {
    prompts::render(
        "delegation/interrupted_report.md",
        prompts::INTERRUPTED_REPORT,
        &[
            ("terminal_report", terminal_report),
            ("progress_snapshot", progress_snapshot),
        ],
    )
}

pub(crate) fn orphaned_summary(
    worker: &str,
    progress_snapshot: Option<&str>,
) -> anyhow::Result<String> {
    match progress_snapshot {
        Some(progress_snapshot) => prompts::render(
            "delegation/orphaned_progress_summary.md",
            prompts::ORPHANED_PROGRESS_SUMMARY,
            &[("worker", worker), ("progress_snapshot", progress_snapshot)],
        ),
        None => prompts::render(
            "delegation/orphaned_summary.md",
            prompts::ORPHANED_SUMMARY,
            &[("worker", worker)],
        ),
    }
}
