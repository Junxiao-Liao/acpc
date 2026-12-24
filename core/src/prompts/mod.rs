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
pub(crate) const CHANNEL_MCP: &str = include_str!("../../prompts/delegation/channel_mcp.md");
pub(crate) const CHANNEL_IPC: &str = include_str!("../../prompts/delegation/channel_ipc.md");
pub(crate) const CHANNEL_FALLBACK: &str =
    include_str!("../../prompts/delegation/channel_fallback.md");
pub(crate) const JOIN_WAKEUP: &str = include_str!("../../prompts/delegation/join_wakeup.md");
pub(crate) const JOIN_STALLED: &str = include_str!("../../prompts/delegation/join_stalled.md");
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
pub(crate) const SESSION_CONTEXT_BRIEF: &str =
    include_str!("../../prompts/delegation/session_context_brief.md");

pub(crate) const HANDOFF_PREFIX: &str = include_str!("../../prompts/handoff/handoff_prefix.md");
pub(crate) const SUMMARIZE_PREFIX: &str = include_str!("../../prompts/handoff/summarize_prefix.md");
pub(crate) const HANDOFF_NEXT_STEP: &str = include_str!("../../prompts/handoff/next_step.md");
pub(crate) const HANDOFF_REPLAY_HEADER: &str =
    include_str!("../../prompts/handoff/replay_header.md");
pub(crate) const HANDOFF_VERBATIM_PREFIX: &str =
    include_str!("../../prompts/handoff/verbatim_prefix.md");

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
