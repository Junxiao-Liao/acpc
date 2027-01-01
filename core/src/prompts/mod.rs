pub(crate) const CURRENT_DATE: &str = include_str!("../../prompts/current_date.md");
pub(crate) const COMMON_DELEGATION_RULES: &str =
    include_str!("../../prompts/delegation/common_rules.md");
pub(crate) const LEAD_COORDINATOR: &str =
    include_str!("../../prompts/delegation/lead_coordinator.md");
pub(crate) const LEAD_FLEXIBLE: &str = include_str!("../../prompts/delegation/lead_flexible.md");
pub(crate) const MIDDLE_COORDINATOR: &str =
    include_str!("../../prompts/delegation/middle_coordinator.md");
pub(crate) const MIDDLE_FLEXIBLE: &str =
    include_str!("../../prompts/delegation/middle_flexible.md");
pub(crate) const WORKER: &str = include_str!("../../prompts/delegation/worker.md");
pub(crate) const NO_NATIVE_DELEGATION: &str =
    include_str!("../../prompts/delegation/no_native_delegation.md");
pub(crate) const CHANNEL_MCP: &str = include_str!("../../prompts/delegation/channel_mcp.md");
pub(crate) const CHANNEL_IPC: &str = include_str!("../../prompts/delegation/channel_ipc.md");
pub(crate) const CHANNEL_FALLBACK: &str =
    include_str!("../../prompts/delegation/channel_fallback.md");
pub(crate) const CHOOSE_CANDIDATE: &str =
    include_str!("../../prompts/delegation/choose_candidate.md");
pub(crate) const CANDIDATE_ARGUMENT_MCP: &str =
    include_str!("../../prompts/delegation/candidate_argument_mcp.md");
pub(crate) const CANDIDATE_ARGUMENT_IPC: &str =
    include_str!("../../prompts/delegation/candidate_argument_ipc.md");
pub(crate) const CANDIDATE_ARGUMENT_FALLBACK: &str =
    include_str!("../../prompts/delegation/candidate_argument_fallback.md");
pub(crate) const CANDIDATE_LINE: &str = include_str!("../../prompts/delegation/candidate_line.md");
pub(crate) const CANDIDATE_LINE_NOTE: &str =
    include_str!("../../prompts/delegation/candidate_line_note.md");
pub(crate) const CANDIDATE_NOTES: &str =
    include_str!("../../prompts/delegation/candidate_notes.md");
pub(crate) const SOLE_CANDIDATE_NOTE: &str =
    include_str!("../../prompts/delegation/sole_candidate_note.md");
pub(crate) const CANDIDATE_LINE_WITH_SLOTS: &str =
    include_str!("../../prompts/delegation/candidate_line_with_slots.md");
pub(crate) const CANDIDATE_LINE_RESTING: &str =
    include_str!("../../prompts/delegation/candidate_line_resting.md");
pub(crate) const CANDIDATE_REPLACED: &str =
    include_str!("../../prompts/delegation/candidate_replaced.md");
pub(crate) const CANDIDATE_WAITS: &str =
    include_str!("../../prompts/delegation/candidate_waits.md");
pub(crate) const CANDIDATE_TRIED_ANYWAY: &str =
    include_str!("../../prompts/delegation/candidate_tried_anyway.md");
pub(crate) const CANCELLED: &str = include_str!("../../prompts/delegation/cancelled.md");
pub(crate) const CANCELLED_WITH_TURN: &str =
    include_str!("../../prompts/delegation/cancelled_with_turn.md");
pub(crate) const CANCELLED_BY_MESSAGE: &str =
    include_str!("../../prompts/delegation/cancelled_by_message.md");
pub(crate) const CANCELLED_BY_STORAGE_ERROR: &str =
    include_str!("../../prompts/delegation/cancelled_by_storage_error.md");
pub(crate) const CANCELLED_BY_REVIEW: &str =
    include_str!("../../prompts/delegation/cancelled_by_review.md");
pub(crate) const CANCELLED_BY_FAILED_PARENT: &str =
    include_str!("../../prompts/delegation/cancelled_by_failed_parent.md");
pub(crate) const DENIED_TOOL: &str = include_str!("../../prompts/delegation/denied_tool.md");
pub(crate) const DENIED_TOOL_RAN: &str =
    include_str!("../../prompts/delegation/denied_tool_ran.md");
pub(crate) const TOOL_LIMITS: &str = include_str!("../../prompts/delegation/tool_limits.md");
pub(crate) const TOOL_LIMITS_ALLOWED: &str =
    include_str!("../../prompts/delegation/tool_limits_allowed.md");
pub(crate) const TOOL_LIMITS_DENIED: &str =
    include_str!("../../prompts/delegation/tool_limits_denied.md");
pub(crate) const QUEUED: &str = include_str!("../../prompts/delegation/queued.md");
pub(crate) const QUEUED_ALTERNATIVES: &str =
    include_str!("../../prompts/delegation/queued_alternatives.md");
pub(crate) const QUEUE_LIMIT: &str = include_str!("../../prompts/delegation/queue_limit.md");
pub(crate) const CANDIDATE_MISSING: &str =
    include_str!("../../prompts/delegation/candidate_missing.md");
pub(crate) const CANDIDATE_UNKNOWN: &str =
    include_str!("../../prompts/delegation/candidate_unknown.md");
pub(crate) const CANDIDATE_GONE: &str = include_str!("../../prompts/delegation/candidate_gone.md");
pub(crate) const JOIN_WAKEUP: &str = include_str!("../../prompts/delegation/join_wakeup.md");
pub(crate) const JOIN_STALLED: &str = include_str!("../../prompts/delegation/join_stalled.md");
pub(crate) const JOIN_OUTCOMES_SECTION: &str =
    include_str!("../../prompts/delegation/join_outcomes_section.md");
pub(crate) const JOIN_REVIEWS_SECTION: &str =
    include_str!("../../prompts/delegation/join_reviews_section.md");
pub(crate) const JOIN_RUNNING_SECTION: &str =
    include_str!("../../prompts/delegation/join_running_section.md");
pub(crate) const JOIN_NEXT_REVIEW: &str =
    include_str!("../../prompts/delegation/join_next_review.md");
pub(crate) const JOIN_NEXT_COMPLETE: &str =
    include_str!("../../prompts/delegation/join_next_complete.md");
pub(crate) const JOIN_NEXT_RUNNING: &str =
    include_str!("../../prompts/delegation/join_next_running.md");
pub(crate) const FALLBACK_ERROR: &str = include_str!("../../prompts/delegation/fallback_error.md");
pub(crate) const FALLBACK_RESULTS: &str =
    include_str!("../../prompts/delegation/fallback_results.md");
pub(crate) const FIRST_PROMPT: &str = include_str!("../../prompts/delegation/first_prompt.md");
pub(crate) const RESUME_CONTEXT: &str = include_str!("../../prompts/delegation/resume_context.md");
pub(crate) const RESUME_CONTINUATION: &str =
    include_str!("../../prompts/delegation/resume_continuation.md");
pub(crate) const RESUME_WRAPPED_TASK: &str =
    include_str!("../../prompts/delegation/resume_wrapped_task.md");
pub(crate) const RESUME_DEFAULT_GUIDANCE: &str =
    include_str!("../../prompts/delegation/resume_default_guidance.md");
pub(crate) const RESUME_INSTRUCTION: &str =
    include_str!("../../prompts/delegation/resume_instruction.md");
pub(crate) const ORPHANED_SUMMARY: &str =
    include_str!("../../prompts/delegation/orphaned_summary.md");
pub(crate) const INTERRUPTED_REPORT: &str =
    include_str!("../../prompts/delegation/interrupted_report.md");
pub(crate) const ORPHANED_PROGRESS_SUMMARY: &str =
    include_str!("../../prompts/delegation/orphaned_progress_summary.md");
pub(crate) const RECOVERY_TRACE_EVENTS: &str =
    include_str!("../../prompts/delegation/recovery_trace_events.md");
pub(crate) const RECOVERY_PROMPTS_SECTION: &str =
    include_str!("../../prompts/delegation/recovery_prompts_section.md");
pub(crate) const RECOVERY_ASSISTANT_SECTION: &str =
    include_str!("../../prompts/delegation/recovery_assistant_section.md");
pub(crate) const RECOVERY_TOOLS_SECTION: &str =
    include_str!("../../prompts/delegation/recovery_tools_section.md");
pub(crate) const RECOVERY_LOCATIONS_SECTION: &str =
    include_str!("../../prompts/delegation/recovery_locations_section.md");
pub(crate) const RECOVERY_NOTICES_SECTION: &str =
    include_str!("../../prompts/delegation/recovery_notices_section.md");
pub(crate) const RECOVERY_COMPACT_TOOLS: &str =
    include_str!("../../prompts/delegation/recovery_compact_tools.md");
pub(crate) const RECOVERY_COMPACT_RECENT_TOOLS: &str =
    include_str!("../../prompts/delegation/recovery_compact_recent_tools.md");
pub(crate) const RECOVERY_COMPACT_ASSISTANT: &str =
    include_str!("../../prompts/delegation/recovery_compact_assistant.md");
pub(crate) const RECOVERY_COMPACT_LOCATIONS: &str =
    include_str!("../../prompts/delegation/recovery_compact_locations.md");
pub(crate) const RECOVERY_COMPACT_NOTICE: &str =
    include_str!("../../prompts/delegation/recovery_compact_notice.md");
pub(crate) const SESSION_CONTEXT_BRIEF: &str =
    include_str!("../../prompts/delegation/session_context_brief.md");

pub(crate) const RESEARCH_LEAD: &str = include_str!("../../prompts/research/lead.md");
pub(crate) const RESEARCH_LEAD_ALONE: &str = include_str!("../../prompts/research/lead_alone.md");
pub(crate) const RESEARCHER: &str = include_str!("../../prompts/research/researcher.md");
pub(crate) const RESEARCH_CHECKER: &str = include_str!("../../prompts/research/checker.md");
pub(crate) const RESEARCH_CHECK_TASK: &str = include_str!("../../prompts/research/check_task.md");
pub(crate) const RESEARCH_REPORT_REFUSED: &str =
    include_str!("../../prompts/research/report_refused.md");
pub(crate) const RESEARCH_REPAIR: &str = include_str!("../../prompts/research/repair.md");
pub(crate) const RESEARCH_NO_TOOLS: &str = include_str!("../../prompts/research/no_tools.md");
pub(crate) const RESEARCH_NO_EDITS: &str = include_str!("../../prompts/research/no_edits.md");
pub(crate) const RESEARCH_TIME_NEARLY_UP: &str =
    include_str!("../../prompts/research/time_nearly_up.md");
pub(crate) const RESEARCH_OPEN_PAGE_FIRST: &str =
    include_str!("../../prompts/research/open_page_first.md");
pub(crate) const RESEARCH_PLAN_WITH_SHELL: &str =
    include_str!("../../prompts/research/plan_with_shell.md");
pub(crate) const RESEARCH_PLAN_WITH_TEXT: &str =
    include_str!("../../prompts/research/plan_with_text.md");
pub(crate) const RESEARCH_SAVE_WITH_SHELL: &str =
    include_str!("../../prompts/research/save_with_shell.md");
pub(crate) const RESEARCH_SAVE_WITH_TEXT: &str =
    include_str!("../../prompts/research/save_with_text.md");
pub(crate) const RESEARCH_REPORT_AS_ANSWER: &str =
    include_str!("../../prompts/research/report_as_answer.md");
pub(crate) const DELEGATION_ADDED_BY_USER: &str =
    include_str!("../../prompts/delegation/added_by_user.md");
pub(crate) const MESSAGE_FROM_PARENT: &str =
    include_str!("../../prompts/delegation/message_from_parent.md");
pub(crate) const BOARD_ARGUMENT_WITH_SHELL: &str =
    include_str!("../../prompts/boards/argument_with_shell.md");
pub(crate) const BOARD_ARGUMENT_WITH_TEXT: &str =
    include_str!("../../prompts/boards/argument_with_text.md");
pub(crate) const BOARD_MEMBER: &str = include_str!("../../prompts/boards/member.md");
pub(crate) const BOARD_MEMBER_WITH_MCP: &str =
    include_str!("../../prompts/boards/member_with_mcp.md");
pub(crate) const BOARD_MEMBER_WITH_SHELL: &str =
    include_str!("../../prompts/boards/member_with_shell.md");
pub(crate) const BOARD_MEMBER_WITH_TEXT: &str =
    include_str!("../../prompts/boards/member_with_text.md");
pub(crate) const BOARD_PUSHED_POST: &str = include_str!("../../prompts/boards/pushed_post.md");
pub(crate) const BOARD_PUSHED_POST_OF_USER: &str =
    include_str!("../../prompts/boards/pushed_post_of_user.md");
pub(crate) const BOARD_PUSH_LIMIT: &str = include_str!("../../prompts/boards/push_limit.md");
pub(crate) const BOARD_POSTS_ARE_DATA: &str =
    include_str!("../../prompts/boards/posts_are_data.md");
pub(crate) const BOARD_READ_AGAIN: &str = include_str!("../../prompts/boards/read_again.md");
pub(crate) const BOARD_OPENED: &str = include_str!("../../prompts/boards/opened.md");
pub(crate) const BOARD_SWARM: &str = include_str!("../../prompts/boards/swarm.md");
pub(crate) const BOARD_JOIN_POSTS_SECTION: &str =
    include_str!("../../prompts/boards/join_posts_section.md");
pub(crate) const RESEARCH_ADDED_BY_USER: &str =
    include_str!("../../prompts/research/added_by_user.md");
pub(crate) const RESEARCH_CONTINUE_RUN: &str =
    include_str!("../../prompts/research/continue_run.md");
pub(crate) const RESEARCH_REPORT_FOR_LEAD: &str =
    include_str!("../../prompts/research/report_for_lead.md");
pub(crate) const RESEARCH_REPORT_CUT: &str = include_str!("../../prompts/research/report_cut.md");

pub(crate) const HANDOFF_PREFIX: &str = include_str!("../../prompts/handoff/handoff_prefix.md");
pub(crate) const SUMMARIZE_PREFIX: &str = include_str!("../../prompts/handoff/summarize_prefix.md");
pub(crate) const SIDE_QUESTION: &str = include_str!("../../prompts/handoff/side_question.md");
pub(crate) const GIT_STATE_UNKNOWN: &str =
    include_str!("../../prompts/handoff/git_state_unknown.md");
pub(crate) const HANDOFF_NEXT_STEP: &str = include_str!("../../prompts/handoff/next_step.md");
pub(crate) const HANDOFF_REPLAY_HEADER: &str =
    include_str!("../../prompts/handoff/replay_header.md");
pub(crate) const EARLIER_CONVERSATION: &str =
    include_str!("../../prompts/handoff/earlier_conversation.md");

pub fn render(
    source: &'static str,
    template: &str,
    values: &[(&str, &str)],
) -> anyhow::Result<String> {
    for (key, _) in values {
        if key.trim().is_empty() {
            anyhow::bail!("prompt template {source} has an empty substitution key");
        }
    }
    let mut rendered = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(start) = rest.find("{{") {
        rendered.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let Some(end) = after.find("}}") else {
            anyhow::bail!("prompt template {source} contains an unclosed placeholder");
        };
        let placeholder = &after[..end];
        let Some((_, value)) = values.iter().find(|(key, _)| *key == placeholder) else {
            anyhow::bail!("prompt template {source} contains an unknown or unrendered placeholder");
        };
        rendered.push_str(value);
        rest = &after[end + 2..];
    }
    rendered.push_str(rest);
    Ok(rendered)
}

pub fn render_static(source: &'static str, template: &str) -> anyhow::Result<String> {
    render(source, template, &[])
}

pub(crate) fn current_date() -> String {
    jiff::ZonedDateTime::now().date().to_string()
}

pub(crate) fn current_date_line() -> anyhow::Result<String> {
    let date = current_date();
    render("current_date.md", CURRENT_DATE, &[("date", &date)])
}
