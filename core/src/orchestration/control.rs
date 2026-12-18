use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex as StdMutex};

use acpc_protocol::negotiation::{Capabilities, Version};
use serde_json::{Value, json};
use tokio::sync::Mutex;
use tokio::task::JoinHandle;

use crate::local_events::LocalEventStore;
use crate::orchestration::child::ChildSession;
use crate::orchestration::ipc_bridge::{
    IpcEndpoint, PreparedShim, fallback_command, prepare_shim, start_listener,
};
use crate::orchestration::mcp_bridge::start_http;
use crate::orchestration::operations;
use crate::orchestration::policy::{DelegationChannel, OrchestrationTier, role_prompt};
use crate::orchestration::projection::ProjectionSender;
use crate::registry::{ActiveOrchestration, LayeringPolicy, Registry};

pub(crate) const MAX_CHILDREN: usize = 8;

#[derive(Clone)]
pub(crate) struct RuntimeOrchestration {
    pub registry: Registry,
    pub store: LocalEventStore,
    pub local_cwd: PathBuf,
    pub active: ActiveOrchestration,
    pub approval_mode: Option<String>,
}

#[derive(Clone)]
pub(crate) struct ActiveContext {
    pub config: RuntimeOrchestration,
    pub sender: ProjectionSender,
    pub scope: String,
    pub tier: OrchestrationTier,
}

#[derive(Clone)]
pub enum WorkerInvocation {
    Spawn { worker: String, task: String },
    Send { worker: String, task: String },
    Cancel { worker: String },
}

pub(crate) enum ChildSlot {
    Idle(Box<ChildSession>),
    Running(RunningChild),
}

#[derive(Clone)]
pub(crate) struct RunningChild {
    pub cancellation: tokio_util::sync::CancellationToken,
    pub completion: std::sync::Arc<Mutex<()>>,
    pub cancellation_notified: bool,
}

pub(crate) struct ControlState {
    pub active: Option<ActiveContext>,
    pub children: BTreeMap<String, ChildSlot>,
    pub next_spawn_seq: u64,
    pub resume_notice_pending: bool,
    pub shutting_down: bool,
    pub cancelled_workers: Vec<String>,
}

pub(crate) struct ControlShared {
    pub token: String,
    pub state: Mutex<ControlState>,
    endpoint: StdMutex<IpcEndpoint>,
}

impl ControlShared {
    pub fn invoke(
        self: &Arc<Self>,
        invocation: WorkerInvocation,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<String, String>> + Send>> {
        let shared = Arc::clone(self);
        Box::pin(async move {
            let active = {
                let state = shared.state.lock().await;
                state.active.clone()
            };
            let Some(active) = active else {
                return Err("subagent delegation is not active for the current turn".to_owned());
            };
            if active.tier == OrchestrationTier::Worker {
                return Err("worker tiers cannot delegate further".to_owned());
            }
            match invocation {
                WorkerInvocation::Spawn { worker, task } => {
                    operations::spawn_subagent(Arc::clone(&shared), active, worker, task).await
                }
                WorkerInvocation::Send { worker, task } => {
                    operations::send_subagent(Arc::clone(&shared), active, worker, task).await
                }
                WorkerInvocation::Cancel { worker } => {
                    operations::cancel_subagent(Arc::clone(&shared), active, worker).await
                }
            }
        })
    }

    pub fn endpoint(&self) -> IpcEndpoint {
        match self.endpoint.lock() {
            Ok(endpoint) => endpoint.clone(),
            Err(_) => IpcEndpoint::new(),
        }
    }

    fn set_endpoint(&self, endpoint: IpcEndpoint) {
        if let Ok(mut current) = self.endpoint.lock() {
            *current = endpoint;
        }
    }
}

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

impl SubagentControl {
    pub(crate) fn same_control(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.owner, &other.owner)
    }

    pub(crate) fn new(resume_notice: bool) -> Self {
        let endpoint = IpcEndpoint::new();
        Self {
            owner: Arc::new(ControlOwner {
                shared: Arc::new(ControlShared {
                    token: random_token(),
                    state: Mutex::new(ControlState {
                        active: None,
                        children: BTreeMap::new(),
                        next_spawn_seq: 0,
                        resume_notice_pending: resume_notice,
                        shutting_down: false,
                        cancelled_workers: Vec::new(),
                    }),
                    endpoint: StdMutex::new(endpoint),
                }),
                tasks: StdMutex::new(Vec::new()),
                shim: StdMutex::new(None),
            }),
        }
    }

    pub(crate) fn shared(&self) -> Arc<ControlShared> {
        Arc::clone(&self.owner.shared)
    }

    pub(crate) fn token(&self) -> &str {
        &self.owner.shared.token
    }

    pub(crate) async fn start_ipc(&self) -> anyhow::Result<()> {
        {
            let tasks = self
                .owner
                .tasks
                .lock()
                .map_err(|_| anyhow::anyhow!("subagent bridge state unavailable"))?;
            if tasks.iter().any(|task| !task.is_finished()) {
                return Ok(());
            }
        }
        let endpoint = self.owner.shared.endpoint();
        let (endpoint, task) = start_listener(&endpoint, self.shared()).await?;
        self.owner.shared.set_endpoint(endpoint);
        let mut tasks = self
            .owner
            .tasks
            .lock()
            .map_err(|_| anyhow::anyhow!("subagent bridge state unavailable"))?;
        tasks.push(task);
        Ok(())
    }

    pub(crate) async fn start_mcp_http(&self) -> anyhow::Result<String> {
        let (endpoint, task) = start_http(self.shared()).await?;
        let mut tasks = self
            .owner
            .tasks
            .lock()
            .map_err(|_| anyhow::anyhow!("subagent bridge state unavailable"))?;
        tasks.push(task);
        Ok(endpoint.url)
    }

    pub(crate) fn endpoint(&self) -> IpcEndpoint {
        self.owner.shared.endpoint()
    }

    pub(crate) fn shim(&self) -> Option<PreparedShim> {
        let mut shim = self.owner.shim.lock().ok()?;
        if shim.is_none() {
            *shim = Some(prepare_shim().ok().flatten());
        }
        shim.as_ref().and_then(Clone::clone)
    }

    pub(crate) fn command_hint(&self) -> String {
        self.shim()
            .map(|shim| shim.command)
            .unwrap_or_else(fallback_command)
    }

    pub(crate) async fn activate(
        &self,
        config: RuntimeOrchestration,
        scope: String,
        tier: OrchestrationTier,
        sender: ProjectionSender,
    ) {
        let mut state = self.owner.shared.state.lock().await;
        state.shutting_down = false;
        state.active = Some(ActiveContext {
            config,
            sender,
            scope,
            tier,
        });
    }

    pub(crate) async fn deactivate(&self) {
        self.owner.shared.state.lock().await.active = None;
    }

    pub(crate) async fn take_resume_notice(&self) -> bool {
        let mut state = self.owner.shared.state.lock().await;
        if state.resume_notice_pending {
            state.resume_notice_pending = false;
            return state.children.is_empty();
        }
        false
    }

    pub(crate) fn set_children_mode<'a>(
        &'a self,
        mode_id: &'a str,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send + 'a>> {
        Box::pin(async move {
            let mut nested_controls = Vec::new();
            {
                let mut state = self.owner.shared.state.lock().await;
                for slot in state.children.values_mut() {
                    if let ChildSlot::Idle(child) = slot {
                        if let Some(native) = child.native.as_mut() {
                            let _ = native.set_mode(mode_id).await;
                        }
                        nested_controls.push(child.control.clone());
                    }
                }
            }
            for child_control in nested_controls {
                child_control.set_children_mode(mode_id).await;
            }
        })
    }

    pub(crate) fn shutdown_children(
        &self,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send + '_>> {
        Box::pin(async move {
            let children = {
                let mut state = self.owner.shared.state.lock().await;
                state.shutting_down = true;
                let children = std::mem::take(&mut state.children);
                if !children.is_empty() {
                    state.resume_notice_pending = true;
                }
                children
            };
            futures_util::future::join_all(children.into_values().map(|slot| async move {
                match slot {
                    ChildSlot::Idle(child) => child.shutdown().await,
                    ChildSlot::Running(running) => {
                        running.cancellation.cancel();
                        drop(running.completion.lock().await);
                    }
                }
            }))
            .await;
        })
    }
}

pub struct SessionDelegation {
    pub(crate) control: SubagentControl,
    pub(crate) tier: OrchestrationTier,
    pub(crate) channel: DelegationChannel,
    pub(crate) bootstrap_pending: bool,
    pub(crate) instructions: String,
    pub(crate) layering_policy: LayeringPolicy,
    pub(crate) system_prompt: Option<String>,
    pub(crate) mcp_servers: Vec<Value>,
}

impl SessionDelegation {
    pub(crate) fn control(&self) -> SubagentControl {
        self.control.clone()
    }
}

pub(crate) async fn configure_session_delegation(
    control: SubagentControl,
    capabilities: Capabilities,
    version: Version,
    active: &ActiveOrchestration,
    tier: OrchestrationTier,
    ipc_injected: bool,
) -> anyhow::Result<SessionDelegation> {
    let mut channel = DelegationChannel::Fallback;
    let mut servers = Vec::new();
    let delegates = tier != OrchestrationTier::Worker;
    let ipc_started = delegates && control.start_ipc().await.is_ok();
    if delegates
        && capabilities.mcp_http
        && let Ok(url) = control.start_mcp_http().await
    {
        servers.push(http_server_config(&url, control.token()));
        channel = DelegationChannel::Mcp;
    } else if delegates
        && capabilities.mcp_stdio
        && ipc_started
        && let Some(config) = stdio_server_config(version, &control)
    {
        servers.push(config);
        channel = DelegationChannel::Mcp;
    } else if ipc_injected && ipc_started {
        channel = DelegationChannel::Ipc;
    }
    let command = if channel == DelegationChannel::Ipc {
        control.command_hint()
    } else {
        String::new()
    };
    let instructions = role_prompt(tier, active, channel, &command, control.token());
    let prompt = capabilities.system_prompt.then(|| instructions.clone());
    let bootstrap_pending = prompt.is_none();
    Ok(SessionDelegation {
        control,
        tier,
        channel,
        bootstrap_pending,
        instructions,
        layering_policy: active.layering_policy,
        system_prompt: prompt,
        mcp_servers: servers,
    })
}

pub(crate) fn delegation_bootstrap(delegation: &SessionDelegation) -> (Option<String>, Vec<Value>) {
    (
        delegation.system_prompt.clone(),
        delegation.mcp_servers.clone(),
    )
}

fn http_server_config(url: &str, token: &str) -> Value {
    json!({
        "type":"http",
        "name":"acpc-subagents",
        "url":url,
        "headers":[{"name":"Authorization","value":format!("Bearer {token}")}]
    })
}

fn stdio_server_config(version: Version, control: &SubagentControl) -> Option<Value> {
    let executable = std::env::current_exe().ok()?;
    let mut config = json!({
        "name":"acpc-subagents",
        "command":executable.to_string_lossy(),
        "args":["_mcp"],
        "env":[
            {"name":"ACPC_SUBAGENT_SOCK","value":control.endpoint().location},
            {"name":"ACPC_SUBAGENT_TOKEN","value":control.token()}
        ]
    });
    if version == Version::V2 {
        config["type"] = json!("stdio");
    }
    Some(config)
}

fn random_token() -> String {
    format!(
        "{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    )
}
