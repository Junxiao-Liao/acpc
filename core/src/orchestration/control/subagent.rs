use super::*;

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
                        assignments: BTreeMap::new(),
                        next_spawn_seq: 0,
                        resume_notice_pending: resume_notice,
                        shutting_down: false,
                        policy_watcher_epoch: 0,
                    }),
                    state_changed: Notify::new(),
                    endpoint: StdMutex::new(endpoint),
                    parent: StdMutex::new(None),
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
    ) -> Uuid {
        let generation = Uuid::new_v4();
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

    pub(crate) async fn take_resume_notice(&self) -> bool {
        let mut state = self.owner.shared.state.lock().await;
        if state.resume_notice_pending {
            state.resume_notice_pending = false;
            return true;
        }
        false
    }

    pub(crate) async fn shutdown_children(&self) {
        let handles = {
            let mut state = self.owner.shared.state.lock().await;
            state.shutting_down = true;
            for entry in state.assignments.values_mut() {
                if entry.live() {
                    entry.cancel_requested = true;
                    entry.cancellation.cancel();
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
        let shared = self.owner.shared.clone();
        let wait = async move {
            loop {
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
                shared.state_changed.notified().await;
            }
        };
        let _ = tokio::time::timeout(std::time::Duration::from_secs(10), wait).await;
    }
}

pub(crate) fn delegation_bootstrap(delegation: &SessionDelegation) -> (Option<String>, Vec<Value>) {
    (
        delegation.system_prompt.clone(),
        delegation.mcp_servers.clone(),
    )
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
        "args":["_mcp"],
        "env":env
    });
    if version == Version::V2 {
        config["type"] = json!("stdio");
    }
    Some(config)
}

pub(crate) fn validate_review_content(
    schema: &ValidatedForm,
    content: &Map<String, Value>,
) -> bool {
    schema.valid_content(content)
}

pub(crate) fn random_token() -> String {
    format!(
        "{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    )
}
