use crate::prompts;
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

pub fn role_prompt(
    tier: OrchestrationTier,
    active: &ActiveOrchestration,
    channel: DelegationChannel,
    command: &str,
) -> anyhow::Result<String> {
    let (source, template) = match (tier, active.delegation_policy) {
        (OrchestrationTier::Worker, _) => ("delegation/worker.md", prompts::WORKER),
        (OrchestrationTier::Middle, DelegationPolicy::Coordinator) => (
            "delegation/middle_coordinator.md",
            prompts::MIDDLE_COORDINATOR,
        ),
        (OrchestrationTier::Middle, DelegationPolicy::Flexible) => {
            ("delegation/middle_flexible.md", prompts::MIDDLE_FLEXIBLE)
        }
        (OrchestrationTier::Lead, DelegationPolicy::Coordinator) => {
            ("delegation/lead_coordinator.md", prompts::LEAD_COORDINATOR)
        }
        (OrchestrationTier::Lead, DelegationPolicy::Flexible) => {
            ("delegation/lead_flexible.md", prompts::LEAD_FLEXIBLE)
        }
    };
    if tier == OrchestrationTier::Worker {
        return prompts::render_static(source, template);
    }
    let channel_rules = channel_instructions(channel, command)?;
    let common_rules = prompts::render_static(
        "delegation/common_rules.md",
        prompts::COMMON_DELEGATION_RULES,
    )?;
    prompts::render(
        source,
        template,
        &[
            ("common_rules", &common_rules),
            ("channel_rules", &channel_rules),
        ],
    )
}

fn channel_instructions(channel: DelegationChannel, command: &str) -> anyhow::Result<String> {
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

pub fn first_prompt(role: &str, task: &str) -> anyhow::Result<String> {
    prompts::render(
        "delegation/first_prompt.md",
        prompts::FIRST_PROMPT,
        &[("role", role), ("task", task)],
    )
}
