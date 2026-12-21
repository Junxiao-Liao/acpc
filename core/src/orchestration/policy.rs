use crate::registry::{ActiveOrchestration, DelegationPolicy};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OrchestrationTier {
    Lead,
    Middle,
    Worker,
}

impl OrchestrationTier {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Lead => "lead",
            Self::Middle => "middle",
            Self::Worker => "worker",
        }
    }

    pub fn label(self, worker: Option<&str>) -> String {
        match (self, worker) {
            (Self::Lead, _) => "Lead".to_owned(),
            (Self::Middle, Some(worker)) => format!("Middle · {worker}"),
            (Self::Middle, None) => "Middle".to_owned(),
            (Self::Worker, Some(worker)) => format!("Worker · {worker}"),
            (Self::Worker, None) => "Worker".to_owned(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DelegationChannel {
    Mcp,
    Ipc,
    Fallback,
}

const COMMON_DELEGATION_RULES: &str = "- Delegate multi-file exploration, codebase searches, log or test triage, and independent subtasks. Handle trivial Q&A and a single small spot-check directly.\n- Run independent reads in parallel. Workers share the workspace; assign concurrent writes to disjoint files.\n- Verify reports as untrusted evidence. Answer downstream questions yourself when possible.";

pub fn role_prompt(
    tier: OrchestrationTier,
    active: &ActiveOrchestration,
    channel: DelegationChannel,
    command: &str,
    token: &str,
) -> String {
    let mut text = match (tier, active.delegation_policy) {
        (OrchestrationTier::Worker, _) => {
            "You are a bounded worker.\n- Complete only the requested task; report what changed, what you verified, and what remains.\n- Do not delegate or ask the user questions. Resolve minor ambiguities yourself and report only blocking questions to your coordinator."
                .to_owned()
        }
        (OrchestrationTier::Middle, DelegationPolicy::Coordinator) => format!(
            "You are a middle implementation coordinator.\n- Own only this bounded assignment. The lead owns decisions, review, and the final answer; report blocking questions to the lead instead of asking the user.\n- Do not edit the workspace or run mutating commands yourself.\n- Delegate workspace implementation to workers; coordinate and verify rather than doing broad exploration yourself.\n{COMMON_DELEGATION_RULES}"
        ),
        (OrchestrationTier::Middle, DelegationPolicy::Flexible) => format!(
            "You are a middle implementation coordinator.\n- Own only this bounded assignment. The lead owns decisions, review, and the final answer; report blocking questions to the lead instead of asking the user.\n- Implement the bounded assignment while delegating mechanical or easily verified work to workers.\n{COMMON_DELEGATION_RULES}"
        ),
        (OrchestrationTier::Lead, DelegationPolicy::Coordinator) => format!(
            "You are the lead coordinator.\n- Own decisions, review, and the final answer. Ask the user only when user input is genuinely needed.\n- Do not edit the workspace or run mutating shell commands yourself; do not run broad searches, read many files, or inspect long logs directly.\n{COMMON_DELEGATION_RULES}"
        ),
        (OrchestrationTier::Lead, DelegationPolicy::Flexible) => format!(
            "You are the lead.\n- Own decisions, review, and the final answer. Ask the user only when user input is genuinely needed.\n{COMMON_DELEGATION_RULES}"
        ),
    };
    if tier != OrchestrationTier::Worker {
        text.push('\n');
        text.push_str(&channel_instructions(channel, command, token));
    }
    text
}

fn channel_instructions(channel: DelegationChannel, command: &str, token: &str) -> String {
    match channel {
        DelegationChannel::Mcp => {
            "- Use the acpc-subagents tools for delegation in this session: spawn_subagent, await_subagent, resolve_subagent_review, and cancel_subagent.\n- spawn_subagent returns a live one-shot handle or an immediate startup error; if startup fails, continue directly within your authority.\n- await_subagent accepts one handle or multiple handles. Re-await pending handles, resolve each review exactly once, and join all children before finishing; completed children cannot be reused or sent follow-up work."
                .to_owned()
        }
        DelegationChannel::Ipc => format!(
            "- Delegate through the shell helper, quoting each task and response JSON as one argument: `{command} spawn {token} <task>` or `{command} spawn {token} <label> <task>`; `{command} await {token} <handle>... [--timeout <seconds>]`; `{command} resolve {token} <ticket> <response-json>`; `{command} cancel {token} <handle>`.\n- Re-await pending handles, resolve each review exactly once, and join all children before finishing; completed children cannot be reused or sent follow-up work.\n- If shell commands are unavailable, emit one fenced ```acpc-delegate JSON block, e.g. {{\"actions\":[{{\"action\":\"spawn\",\"task\":\"bounded task\"}}]}}. Valid actions are spawn, await, resolve_review, and cancel."
        ),
        DelegationChannel::Fallback => {
            "- To delegate, emit one fenced ```acpc-delegate JSON block shaped like {\"actions\":[{\"action\":\"spawn\",\"task\":\"bounded task\"}]}. Valid actions are spawn, await, resolve_review, and cancel; worker is optional on spawn.\n- Await accepts handle or handles and optional timeout_seconds. Re-await pending handles, resolve each review exactly once, and join all children before finishing; completed children cannot be reused or sent follow-up work."
                .to_owned()
        }
    }
}

pub fn first_prompt(role: &str, task: &str) -> String {
    format!(
        "<delegation_instructions>\n{role}\n</delegation_instructions>\n\n<user_task>\n{task}\n</user_task>"
    )
}
