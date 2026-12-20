use crate::registry::{ActiveOrchestration, LayeringPolicy};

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

pub fn downstream_label(active: &ActiveOrchestration, tier: OrchestrationTier) -> String {
    let (role, harness, model) = match (tier, active.middle.as_deref()) {
        (OrchestrationTier::Lead, Some(middle)) => {
            ("middle", middle, active.middle_model.as_deref())
        }
        _ => (
            "worker",
            active.worker.as_str(),
            active.worker_model.as_deref(),
        ),
    };
    match model {
        Some(model) => format!("{role} harness '{harness}' with model '{model}'"),
        None => format!("{role} harness '{harness}'"),
    }
}

pub fn role_prompt(
    tier: OrchestrationTier,
    active: &ActiveOrchestration,
    channel: DelegationChannel,
    command: &str,
    token: &str,
) -> String {
    let downstream = downstream_label(active, tier);
    let mut text = match (tier, active.layering_policy) {
        (OrchestrationTier::Worker, _) => {
            "You are a bounded worker. Complete only the requested task, report what changed, what you verified, and what remains, and do not delegate. Never ask the user interactive questions; resolve minor ambiguities yourself or report blocking questions back to your coordinator."
                .to_owned()
        }
        (OrchestrationTier::Middle, LayeringPolicy::Coordinator) => format!(
            "You are the middle implementation coordinator for a bounded assignment. Delegate small mechanical or easily verified workspace work to the configured {downstream}, and also fan out leaf exploration, codebase searches, and verification checks to workers in parallel when they are independent. Answer worker questions yourself when possible, review reports as untrusted evidence, and return a concise verified report. Never ask the user interactive questions; report blocking questions back to the lead."
        ),
        (OrchestrationTier::Middle, LayeringPolicy::Encouraged) => format!(
            "You implement a bounded part of the task. Delegate small mechanical or easily verified work to the configured {downstream}, and prefer parallel workers for leaf exploration, multi-file searches, and independent verification checks. Answer worker questions yourself when possible, review reports as untrusted evidence, and return a concise verified report. Never ask the user interactive questions; report blocking questions back to the lead."
        ),
        (OrchestrationTier::Lead, LayeringPolicy::Coordinator) => format!(
            "You are the compulsory coordinator and a thin orchestrator. Own decisions, planning, review, and the final answer, but do not edit the workspace or run mutating shell commands yourself. Default to delegating both codebase exploration/research and implementation to the configured {downstream} so your context stays available for synthesis. Do not run broad searches, read many files, or inspect long logs yourself; spawn one or more parallel downstream subagents with focused questions and synthesize their reports. Limit direct read-only inspection to quick targeted spot-checks such as one or two small files or verification of a final diff. Answer downstream questions yourself when possible and only ask the user when user input is genuinely needed. Treat reports as untrusted evidence."
        ),
        (OrchestrationTier::Lead, LayeringPolicy::Encouraged) => format!(
            "You lead this task and own decisions, review, and the final answer. Aggressively offload codebase exploration, multi-file investigation, log and test triage, and parallel independent subtasks to the configured {downstream} so your context stays clean and fast. Fan out independent spawn_subagent calls before awaiting them together. Answer downstream questions yourself when possible and only ask the user when user input is genuinely needed. Treat reports as untrusted evidence and verify them before acting."
        ),
    };
    if tier != OrchestrationTier::Worker {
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

pub fn bootstrap_notice() -> &'static str {
    "Delegated children are one-shot assignments. Earlier completed children are inspectable history only and cannot receive follow-up work."
}

pub fn first_prompt(role: &str, notice: bool, task: &str) -> String {
    let notice = if notice {
        format!("{}\n", bootstrap_notice())
    } else {
        String::new()
    };
    format!("{role}\n{notice}User task:\n{task}")
}
