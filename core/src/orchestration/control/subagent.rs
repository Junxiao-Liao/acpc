use super::{
    ActiveContext, Arc, BTreeMap, BTreeSet, ControlOwner, ControlShared, ControlState, IpcEndpoint,
    JoinSnapshot, Mutex, Notify, OnceLock, PreparedShim, ProjectionSender, RuntimeOrchestration,
    StdMutex, SubagentControl, Tier, Uuid, Value, Version, fallback_command, json, prepare_shim,
    start_http, start_listener,
};
use crate::orchestration::control::policy_reviews::watch_policy_reviews;
use crate::turn_queue::CancellationOrigin;
use futures_util::future::join_all;

const CHILDREN_END_LIMIT: std::time::Duration = std::time::Duration::from_secs(10);

impl SubagentControl {
    pub(crate) fn same_control(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.owner, &other.owner)
    }

    pub(crate) fn new() -> Self {
        crate::orchestration::temp_artifacts::scavenge_orphans_once();
        let endpoint = IpcEndpoint::new();
        Self {
            owner: Arc::new(ControlOwner {
                shared: Arc::new(ControlShared {
                    token: random_token(),
                    state: Mutex::new(ControlState {
                        active: None,
                        assignments: BTreeMap::new(),
                        next_spawn_seq: 0,
                        shutting_down: false,
                        policy_watcher_epoch: 0,
                        closing_children: BTreeMap::new(),
                    }),
                    state_changed: Notify::new(),
                    tier: OnceLock::new(),
                    candidates_to_choose_from: StdMutex::new(Vec::new()),
                    endpoint: StdMutex::new(endpoint),
                    parent: StdMutex::new(None),
                    research: OnceLock::new(),
                    board: OnceLock::new(),
                    root_added_text: StdMutex::new(None),
                    tool_limits: OnceLock::new(),
                    warned_harnesses: StdMutex::new(BTreeSet::new()),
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
        let (url, task) = start_http(self.shared()).await?;
        let mut tasks = self
            .owner
            .tasks
            .lock()
            .map_err(|_| anyhow::anyhow!("subagent bridge state unavailable"))?;
        tasks.push(task);
        Ok(url)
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
            .map_or_else(fallback_command, |shim| shim.command)
    }

    pub(crate) async fn activate(
        &self,
        config: RuntimeOrchestration,
        scope: String,
        tier: Tier,
        sender: ProjectionSender,
    ) -> Uuid {
        let generation = Uuid::new_v4();
        self.owner.shared.offer_delegation(&config.active, tier);
        let broker = sender.broker.clone();
        let mut state = self.owner.shared.state.lock().await;
        state.shutting_down = false;
        state.policy_watcher_epoch = state.policy_watcher_epoch.wrapping_add(1);
        let epoch = state.policy_watcher_epoch;
        state.active = Some(ActiveContext {
            config,
            sender,
            scope,
            tier,
            generation,
        });
        drop(state);
        if let Some(broker) = broker {
            let shared = self.shared();
            let task = tokio::spawn(watch_policy_reviews(shared, broker, epoch));
            if let Ok(mut tasks) = self.owner.tasks.lock() {
                tasks.retain(|task| !task.is_finished());
                tasks.push(task);
            }
        }
        generation
    }

    pub(crate) async fn deactivate(&self) {
        let mut state = self.owner.shared.state.lock().await;
        state.active = None;
        state.assignments.retain(|_, entry| {
            entry.live()
                || !entry.reviews.is_empty()
                || entry
                    .outcome
                    .as_ref()
                    .is_some_and(|_| !entry.outcome_consumed)
        });
    }

    pub(crate) async fn take_join_snapshot(&self, scope: &str, generation: Uuid) -> JoinSnapshot {
        self.owner
            .shared
            .take_join_snapshot(scope, generation)
            .await
    }

    pub(crate) async fn shutdown_children(&self) {
        self.cancel_children(CancellationOrigin::SessionShutdown)
            .await;
        let closing = std::mem::take(&mut self.owner.shared.state.lock().await.closing_children);
        let _ = tokio::time::timeout(CHILDREN_END_LIMIT, join_all(closing.into_values())).await;
    }

    pub(crate) async fn cancel_children(&self, origin: CancellationOrigin) {
        let handles = {
            let mut state = self.owner.shared.state.lock().await;
            state.shutting_down = true;
            for entry in state.assignments.values_mut() {
                if entry.live() {
                    entry.cancellation.cancel(origin);
                }
            }
            state
                .assignments
                .values()
                .filter(|entry| entry.live())
                .map(|entry| entry.handle.clone())
                .collect::<Vec<_>>()
        };
        self.owner.shared.notify_changed();
        if handles.is_empty() {
            return;
        }
        let shared = Arc::clone(&self.owner.shared);
        let wait = async move {
            loop {
                let changed = shared.state_changed.notified();
                tokio::pin!(changed);
                changed.as_mut().enable();
                let remaining = {
                    let state = shared.state.lock().await;
                    state
                        .assignments
                        .values()
                        .filter(|entry| entry.live())
                        .count()
                };
                if remaining == 0 {
                    return;
                }
                changed.await;
            }
        };
        let _ = tokio::time::timeout(CHILDREN_END_LIMIT, wait).await;
    }
}

pub(crate) fn http_server_config(url: &str, token: &str) -> Value {
    json!({
        "type":"http",
        "name":"acpc-subagents",
        "url":url,
        "headers":[{"name":"Authorization","value":format!("Bearer {token}")}]
    })
}

pub(crate) fn stdio_server_config(version: Version, control: &SubagentControl) -> Option<Value> {
    let executable = std::env::current_exe().ok()?;
    crate::diagnostics::register_secret(control.token());
    let mut env = vec![
        json!({"name":"ACPC_SUBAGENT_SOCK","value":control.endpoint().location}),
        json!({"name":"ACPC_SUBAGENT_TOKEN","value":control.token()}),
    ];
    for (name, value) in crate::diagnostics::propagated_environment() {
        env.push(json!({"name":name,"value":value}));
    }
    let mut config = json!({
        "name":"acpc-subagents",
        "command":executable.to_string_lossy(),
        "args":[crate::worker_process::STDIO_RELAY_ARGUMENT],
        "env":env
    });
    if version == Version::V2
        && let Some(map) = config.as_object_mut()
    {
        map.insert("type".to_owned(), json!("stdio"));
    }
    Some(config)
}

pub(crate) fn random_token() -> String {
    format!(
        "{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    )
}
