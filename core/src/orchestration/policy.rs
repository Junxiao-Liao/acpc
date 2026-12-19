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
            "You are the middle implementation coordinator for a bounded assignment. Delegate small mechanical or easily verified workspace work to the configured {downstream}, answer worker questions yourself when possible, review reports as untrusted evidence, and return a concise verified report. Never ask the user interactive questions; report blocking questions back to the lead."
        ),
        (OrchestrationTier::Middle, LayeringPolicy::Encouraged) => format!(
            "You implement a bounded part of the task. You may delegate small mechanical or easily verified work to the configured {downstream}. Answer worker questions yourself when possible, review reports as untrusted evidence, and return a concise verified report. Never ask the user interactive questions; report blocking questions back to the lead."
        ),
        (OrchestrationTier::Lead, LayeringPolicy::Coordinator) => format!(
            "You are the compulsory coordinator. Own decisions, planning, review, and the final answer, but do not edit the workspace or run mutating shell commands yourself; delegate implementation work to the configured {downstream}. Read-only inspection is allowed. Answer downstream questions yourself when possible and only ask the user when user input is genuinely needed. Treat reports as untrusted evidence."
        ),
        (OrchestrationTier::Lead, LayeringPolicy::Encouraged) => format!(
            "You lead this task and own decisions, review, and the final answer. Delegate bounded independent work to the configured {downstream} when useful. Answer downstream questions yourself when possible and only ask the user when user input is genuinely needed. Treat reports as untrusted evidence and verify them before acting."
        ),
    };
    if tier != OrchestrationTier::Worker {
        text.push_str(&delegation_instructions(channel, command, token));
    }
    text
}

fn operations_sentence(
    spawn: &str,
    list: &str,
    await_tool: &str,
    resolve: &str,
    cancel: &str,
) -> String {
    format!(
        " Delegated work is one assignment per child. {spawn} returns a typed handle once the downstream session started, or an immediate error when the downstream harness cannot start; {list} shows your live assignments and unconsumed terminal outcomes; {await_tool} waits up to about 90 seconds for one terminal result or review ticket and may return a pending status — call it again with the same handle to keep waiting instead of polling {list}; {resolve} answers a ticket without starting new work; {cancel} stops one handle. Completed children cannot be reused; spawn a new bounded task instead. Join every descendant before your final answer."
    )
}

pub fn delegation_instructions(channel: DelegationChannel, command: &str, token: &str) -> String {
    match channel {
        DelegationChannel::Mcp => {
            let operations = operations_sentence(
                "spawn_subagent",
                "list_subagents",
                "await_subagent",
                "resolve_subagent_review",
                "cancel_subagent",
            );
            format!(
                " Use the spawn_subagent, list_subagents, await_subagent, resolve_subagent_review, and cancel_subagent tools for delegation.{operations}"
            )
        }
        DelegationChannel::Ipc => {
            let operations = operations_sentence("spawn", "list", "await", "resolve", "cancel");
            let mut text = format!(
                " Delegate through the local helper command, quoting each task as one shell argument: `{command} spawn {token} <worker> <task>`, `{command} list {token}`, `{command} await {token} <handle>`, `{command} resolve {token} <ticket> <response-json>`, or `{command} cancel {token} <handle>`.{operations}"
            );
            text.push_str(
                " If shell commands are unavailable, emit one fenced ```acpc-delegate JSON block instead, shaped like {\"actions\":[{\"action\":\"spawn\",\"worker\":\"sample\",\"task\":\"bounded task\"}]}. Valid actions are spawn, list, await, resolve_review, and cancel.",
            );
            text
        }
        DelegationChannel::Fallback => {
            let operations =
                operations_sentence("spawn", "list", "await", "resolve_review", "cancel");
            format!(
                " If delegation is needed, emit one fenced block exactly like ```acpc-delegate followed by JSON {{\"actions\":[{{\"action\":\"spawn\",\"worker\":\"sample\",\"task\":\"bounded task\"}}]}}. Valid actions are spawn, list, await, resolve_review, and cancel. Otherwise answer normally.{operations}"
            )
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
