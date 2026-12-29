use acpc_protocol::orchestration::Tier;

use super::seat::{ResearchRole, ResearchSeat};
use crate::orchestration::policy::{
    DelegationChannel, channel_instructions, choose_candidate_rule, common_delegation_rules,
};
use crate::prompts;
use crate::registry::ActiveOrchestration;

pub(crate) fn research_instructions(
    seat: &ResearchSeat,
    active: &ActiveOrchestration,
    channel: DelegationChannel,
    command: &str,
) -> anyhow::Result<String> {
    match seat.role {
        ResearchRole::Lead => lead_instructions(seat, active, channel, command),
        ResearchRole::Checker => {
            prompts::render_static("research/checker.md", prompts::RESEARCH_CHECKER)
        }
        ResearchRole::Researcher => prompts::render(
            "research/researcher.md",
            prompts::RESEARCHER,
            &[("channel_rules", &save_rule(channel, command)?)],
        ),
    }
}

pub(crate) fn no_edits() -> anyhow::Result<String> {
    trimmed("research/no_edits.md", prompts::RESEARCH_NO_EDITS)
}

pub(crate) fn no_tools() -> anyhow::Result<String> {
    trimmed("research/no_tools.md", prompts::RESEARCH_NO_TOOLS)
}

pub(crate) fn time_nearly_up() -> anyhow::Result<String> {
    trimmed(
        "research/time_nearly_up.md",
        prompts::RESEARCH_TIME_NEARLY_UP,
    )
}

pub(super) fn open_page_first() -> anyhow::Result<String> {
    trimmed(
        "research/open_page_first.md",
        prompts::RESEARCH_OPEN_PAGE_FIRST,
    )
}

pub(super) fn check_task(payload: &str) -> anyhow::Result<String> {
    prompts::render(
        "research/check_task.md",
        prompts::RESEARCH_CHECK_TASK,
        &[("payload", payload)],
    )
}

pub(super) fn report_refused(problems: &str) -> anyhow::Result<String> {
    prompts::render(
        "research/report_refused.md",
        prompts::RESEARCH_REPORT_REFUSED,
        &[("problems", problems)],
    )
}

pub(super) fn repair_report(problems: &str) -> anyhow::Result<String> {
    prompts::render(
        "research/repair.md",
        prompts::RESEARCH_REPAIR,
        &[("problems", problems)],
    )
}

pub(super) fn added_by_user(text: &str) -> anyhow::Result<String> {
    prompts::render(
        "research/added_by_user.md",
        prompts::RESEARCH_ADDED_BY_USER,
        &[("text", text)],
    )
}

pub(super) fn continue_run(payload: &str) -> anyhow::Result<String> {
    prompts::render(
        "research/continue_run.md",
        prompts::RESEARCH_CONTINUE_RUN,
        &[("payload", payload)],
    )
}

pub(super) fn report_for_lead(report: &str, text: &str) -> anyhow::Result<String> {
    prompts::render(
        "research/report_for_lead.md",
        prompts::RESEARCH_REPORT_FOR_LEAD,
        &[("report", report), ("text", text)],
    )
}

pub(super) fn report_cut() -> anyhow::Result<String> {
    trimmed("research/report_cut.md", prompts::RESEARCH_REPORT_CUT)
}

fn trimmed(source: &'static str, template: &str) -> anyhow::Result<String> {
    prompts::render_static(source, template).map(|text| text.trim_end().to_owned())
}

fn lead_instructions(
    seat: &ResearchSeat,
    active: &ActiveOrchestration,
    channel: DelegationChannel,
    command: &str,
) -> anyhow::Result<String> {
    let limits = &seat.handle.limits;
    if limits.one_agent() {
        return prompts::render(
            "research/lead_alone.md",
            prompts::RESEARCH_LEAD_ALONE,
            &[
                ("max_questions", &limits.questions.to_string()),
                ("channel_rules", &record_rules(channel, command)?),
            ],
        );
    }
    let mut rules = vec![
        common_delegation_rules()?,
        channel_instructions(channel, command)?,
        record_rules(channel, command)?,
    ];
    let candidates = active.candidates_to_choose_from(Tier::Worker);
    if !candidates.is_empty() {
        rules.push(choose_candidate_rule(candidates, channel)?);
    }
    let rules = join_sections(rules);
    prompts::render(
        "research/lead.md",
        prompts::RESEARCH_LEAD,
        &[
            ("max_questions", &limits.questions.to_string()),
            ("max_workers", &limits.workers_at_once.to_string()),
            ("max_assignments", &limits.workers_in_total.to_string()),
            ("delegation_rules", &rules),
        ],
    )
}

fn record_rules(channel: DelegationChannel, command: &str) -> anyhow::Result<String> {
    let mut rules = vec![plan_rule(channel, command)?, save_rule(channel, command)?];
    if channel != DelegationChannel::Mcp {
        rules.push(prompts::RESEARCH_REPORT_AS_ANSWER.to_owned());
    }
    Ok(join_sections(rules))
}

fn join_sections(parts: impl IntoIterator<Item = String>) -> String {
    parts
        .into_iter()
        .map(|part| part.trim_end().to_owned())
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

fn plan_rule(channel: DelegationChannel, command: &str) -> anyhow::Result<String> {
    channel_rule(
        channel,
        command,
        (
            "research/plan_with_shell.md",
            prompts::RESEARCH_PLAN_WITH_SHELL,
        ),
        (
            "research/plan_with_text.md",
            prompts::RESEARCH_PLAN_WITH_TEXT,
        ),
    )
}

fn save_rule(channel: DelegationChannel, command: &str) -> anyhow::Result<String> {
    channel_rule(
        channel,
        command,
        (
            "research/save_with_shell.md",
            prompts::RESEARCH_SAVE_WITH_SHELL,
        ),
        (
            "research/save_with_text.md",
            prompts::RESEARCH_SAVE_WITH_TEXT,
        ),
    )
}

fn channel_rule(
    channel: DelegationChannel,
    command: &str,
    (shell_source, shell): (&'static str, &'static str),
    (text_source, text): (&'static str, &'static str),
) -> anyhow::Result<String> {
    match channel {
        DelegationChannel::Mcp => Ok(String::new()),
        DelegationChannel::Ipc => prompts::render(shell_source, shell, &[("command", command)]),
        DelegationChannel::Fallback => prompts::render_static(text_source, text),
    }
}
