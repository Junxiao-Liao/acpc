use acpc_protocol::orchestration::Tier;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex as StdMutex, OnceLock};

use acpc_protocol::negotiation::{Capabilities, Version};
use acpc_protocol::orchestration::{
    AssignmentLifecycle, DelegatedTask, DelegationOperation, ResearchOperation, ReviewResponse,
    SubagentDescriptor, SubagentOutcome, SubagentReview,
};
use serde_json::{Value, json};
use tokio::sync::{Mutex, Notify, oneshot};
use tokio::task::JoinHandle;
use uuid::Uuid;

use crate::approvals::elicitation_form::ValidatedForm;
use crate::approvals::elicitation_request::decision_reply;
use crate::approvals::permission_request::reply as permission_reply;
use crate::approvals::review_routing::{
    DecisionReviewRouter, ReviewCancelFuture, ReviewOpenFuture, RoutedFormReview,
    RoutedPermissionReview,
};
use crate::local_events::LocalEventStore;
use crate::orchestration::boards::instructions_for_member;
use crate::orchestration::concurrency::{AgentSlots, CountedAgent};
use crate::orchestration::ipc_bridge::{IpcEndpoint, start_listener};
use crate::orchestration::ipc_shim::{PreparedShim, fallback_command, prepare_shim};
use crate::orchestration::mcp_http::start_http;
use crate::orchestration::operations;
use crate::orchestration::policy::{DelegationChannel, role_prompt};
use crate::orchestration::projection::ProjectionSender;
use crate::registry::{ActiveOrchestration, DelegationPolicy, Registry, TierCandidate};
use crate::research::{ResearchHandle, ResearchRole, ResearchSeat, research_instructions};

mod policy_reviews;
mod review_router;
mod subagent;

use subagent::{http_server_config, stdio_server_config};

pub(crate) const MAX_CHILDREN: usize = 64;

mod dispatch;
mod review;
mod state;

pub(crate) use review::{AssignmentReview, OpenReviews, ReviewExpectation, ReviewReopen};
pub use state::WorkerInvocation;
pub(crate) use state::{
    ActiveContext, AssignmentEntry, AssignmentLaunch, ControlShared, ControlState, JoinSnapshot,
    JoinState, ParentLink, ParentReviewRouter, RuntimeOrchestration, label_beside,
};

struct ControlOwner {
    shared: Arc<ControlShared>,
    tasks: StdMutex<Vec<JoinHandle<()>>>,
    shim: StdMutex<Option<Option<PreparedShim>>>,
}

impl Drop for ControlOwner {
    fn drop(&mut self) {
        if let Ok(mut tasks) = self.tasks.lock() {
            for task in tasks.drain(..) {
                task.abort();
            }
        }
        self.shared.endpoint().cleanup();
        if let Ok(shim) = self.shim.lock()
            && let Some(Some(shim)) = shim.as_ref()
        {
            let _ = std::fs::remove_dir_all(&shim.directory);
        }
    }
}

#[derive(Clone)]
pub(crate) struct SubagentControl {
    owner: Arc<ControlOwner>,
}

pub struct SessionDelegation {
    pub(crate) control: SubagentControl,
    pub(crate) tier: Tier,
    pub(crate) channel: DelegationChannel,
    pub(crate) bootstrap_pending: bool,
    pub(crate) instructions: String,
    pub(crate) delegation_policy: DelegationPolicy,
    pub(crate) system_prompt: Option<String>,
    pub(crate) mcp_servers: Vec<Value>,
}

impl SessionDelegation {
    pub(crate) fn control(&self) -> SubagentControl {
        self.control.clone()
    }

    pub(crate) fn current_instructions(
        &self,
        active: &ActiveOrchestration,
    ) -> anyhow::Result<String> {
        delegation_instructions(&self.control, self.tier, active, self.channel)
    }
}

pub(crate) async fn configure_session_delegation(
    control: SubagentControl,
    capabilities: Capabilities,
    version: Version,
    active: &ActiveOrchestration,
    tier: Tier,
) -> anyhow::Result<SessionDelegation> {
    let mut channel = DelegationChannel::Fallback;
    let mut servers = Vec::new();
    let has_tools = control.owner.shared.offers_tools(tier);
    control.owner.shared.offer_delegation(active, tier);
    if has_tools
        && capabilities.mcp_http
        && let Ok(url) = control.start_mcp_http().await
    {
        servers.push(http_server_config(&url, control.token()));
        channel = DelegationChannel::Mcp;
    } else if has_tools
        && capabilities.mcp_stdio
        && control.start_ipc().await.is_ok()
        && let Some(config) = stdio_server_config(version, &control)
    {
        servers.push(config);
        channel = DelegationChannel::Mcp;
    } else if has_tools && control.start_ipc().await.is_ok() {
        channel = DelegationChannel::Ipc;
    }
    session_delegation(control, capabilities, active, tier, (channel, servers))
}

pub(crate) fn configure_delegation_by_text(
    control: SubagentControl,
    capabilities: Capabilities,
    active: &ActiveOrchestration,
    tier: Tier,
) -> anyhow::Result<SessionDelegation> {
    control.owner.shared.offer_delegation(active, tier);
    let by_text = (DelegationChannel::Fallback, Vec::new());
    session_delegation(control, capabilities, active, tier, by_text)
}

fn session_delegation(
    control: SubagentControl,
    capabilities: Capabilities,
    active: &ActiveOrchestration,
    tier: Tier,
    (channel, mcp_servers): (DelegationChannel, Vec<Value>),
) -> anyhow::Result<SessionDelegation> {
    let instructions = delegation_instructions(&control, tier, active, channel)?;
    let prompt = if capabilities.system_prompt {
        if control.owner.shared.checks_citations() {
            Some(instructions.clone())
        } else {
            let date_line = crate::prompts::current_date_line()?;
            Some(format!("{}\n{date_line}", instructions.trim_end()))
        }
    } else {
        None
    };
    let bootstrap_pending = prompt.is_none();
    Ok(SessionDelegation {
        control,
        tier,
        channel,
        bootstrap_pending,
        instructions,
        delegation_policy: active.delegation_policy,
        system_prompt: prompt,
        mcp_servers,
    })
}

fn delegation_instructions(
    control: &SubagentControl,
    tier: Tier,
    active: &ActiveOrchestration,
    channel: DelegationChannel,
) -> anyhow::Result<String> {
    let command = match channel {
        DelegationChannel::Ipc => control.command_hint(),
        DelegationChannel::Mcp | DelegationChannel::Fallback => String::new(),
    };
    match control.owner.shared.research_seat() {
        Some(seat) => research_instructions(seat, active, channel, &command),
        None => {
            let role = role_prompt(tier, active, channel, &command)?;
            match control.owner.shared.board_seat() {
                None => Ok(role),
                Some(seat) => Ok(format!(
                    "{}\n\n{}",
                    role.trim_end(),
                    instructions_for_member(seat, channel, &command)?
                )),
            }
        }
    }
}
