use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use serde_json::Value;
use tokio::sync::watch;
use tokio::time::Instant;

use crate::orchestration::permission::tool_command_text;
use crate::orchestration::usage_update::ContextUsage;

const TOOL_NAME_CHARS: usize = 120;

#[derive(Clone, Copy)]
pub(crate) struct SilenceLimits {
    pub without_open_tool: Duration,
    pub with_open_tool: Duration,
}

pub(crate) struct Silence {
    pub limit: Duration,
    pub open_tool: Option<String>,
}

#[derive(Clone)]
pub(crate) struct SignsOfLife {
    last: watch::Sender<Instant>,
    context: watch::Sender<Option<ContextUsage>>,
    open_tools: watch::Sender<BTreeMap<String, String>>,
    leader: Option<Arc<LeaderOfWorker>>,
    progress: Arc<AtomicU64>,
    finished_tools: Arc<AtomicU64>,
}

struct LeaderOfWorker {
    signs: SignsOfLife,
    _worker_is_running: watch::Receiver<Instant>,
}

impl Drop for LeaderOfWorker {
    fn drop(&mut self) {
        self.signs.show();
    }
}

impl SignsOfLife {
    pub(crate) fn new() -> Self {
        Self {
            last: watch::Sender::new(Instant::now()),
            context: watch::Sender::new(None),
            open_tools: watch::Sender::default(),
            leader: None,
            progress: Arc::default(),
            finished_tools: Arc::default(),
        }
    }

    pub(crate) fn of_new_worker(&self) -> Self {
        Self {
            leader: Some(Arc::new(LeaderOfWorker {
                signs: self.clone(),
                _worker_is_running: self.last.subscribe(),
            })),
            ..Self::new()
        }
    }

    pub(crate) fn show(&self) {
        self.last.send_replace(Instant::now());
        if let Some(leader) = self.leader.as_ref() {
            leader.signs.show();
        }
    }

    pub(crate) fn follow(&self, update: &Value, context: Option<ContextUsage>) {
        if context.is_some() {
            self.context.send_replace(context);
        }
        self.follow_tool(update);
        if is_progress_update(update) {
            self.progress.fetch_add(1, Ordering::Relaxed);
            self.show();
        }
    }

    fn follow_tool(&self, update: &Value) {
        let kind = update.get("sessionUpdate").and_then(Value::as_str);
        let status = update.get("status").and_then(Value::as_str);
        let Some(id) = update.get("toolCallId").and_then(Value::as_str) else {
            return;
        };
        match (kind, status) {
            (_, Some(ending @ ("completed" | "failed" | "cancelled"))) => {
                if ending == "completed" {
                    self.finished_tools.fetch_add(1, Ordering::Relaxed);
                }
                self.open_tools
                    .send_if_modified(|tools| tools.remove(id).is_some());
            }
            (Some("tool_call"), _) | (Some("tool_call_update"), Some(_)) => {
                self.open_tools.send_modify(|tools| {
                    let name = tools.entry(id.to_owned()).or_default();
                    if let Some(shown) = shown_name(update) {
                        *name = shown;
                    }
                });
            }
            _ => {}
        }
    }

    pub(crate) fn prompt_ended(&self) {
        self.open_tools.send_replace(BTreeMap::new());
    }

    pub(crate) fn progress(&self) -> u64 {
        self.progress.load(Ordering::Relaxed)
    }

    pub(crate) fn finished_tools(&self) -> u64 {
        self.finished_tools.load(Ordering::Relaxed)
    }

    pub(crate) fn start_with_empty_context(&self) {
        self.context.send_replace(None);
        self.show();
    }

    pub(crate) async fn missing_with_full_context(
        &self,
        limit: Duration,
        waits_for_others: impl Fn() -> bool,
    ) {
        let nearly_full =
            |context: &Option<ContextUsage>| context.is_some_and(ContextUsage::nearly_full);
        let mut context = self.context.subscribe();
        loop {
            if context.wait_for(nearly_full).await.is_err() {
                return std::future::pending().await;
            }
            let limits = SilenceLimits {
                without_open_tool: limit,
                with_open_tool: limit,
            };
            self.missing_for(limits, &waits_for_others).await;
            if nearly_full(&self.context.borrow()) {
                return;
            }
        }
    }

    pub(crate) async fn missing_for(
        &self,
        limits: SilenceLimits,
        waits_for_others: impl Fn() -> bool,
    ) -> Silence {
        let mut open_tools = self.open_tools.subscribe();
        loop {
            let open_tool = open_tools.borrow_and_update().values().last().cloned();
            let limit = match open_tool {
                Some(_) => limits.with_open_tool,
                None => limits.without_open_tool,
            };
            let left = limit.saturating_sub(self.last.borrow().elapsed());
            if left.is_zero() {
                let runs_workers = self.last.receiver_count() > 0;
                if !runs_workers && !waits_for_others() {
                    return Silence { limit, open_tool };
                }
                self.show();
            }
            tokio::select! {
                _ = tokio::time::sleep(left) => {}
                _ = open_tools.changed() => {}
            }
        }
    }
}

fn shown_name(tool_call: &Value) -> Option<String> {
    tool_command_text(tool_call)
        .as_deref()
        .or_else(|| tool_call.get("title").and_then(Value::as_str))
        .and_then(|text| text.lines().find(|line| !line.trim().is_empty()))
        .map(|line| line.trim().chars().take(TOOL_NAME_CHARS).collect())
}

fn is_progress_update(update: &Value) -> bool {
    let kind = update.get("sessionUpdate").and_then(Value::as_str);
    match kind {
        Some("agent_message_chunk" | "agent_thought_chunk") => update
            .pointer("/content/text")
            .and_then(Value::as_str)
            .is_none_or(|text| !text.is_empty()),
        Some(
            "agent_message"
            | "agent_thought"
            | "tool_call"
            | "tool_call_update"
            | "tool_call_content_chunk"
            | "terminal_update"
            | "terminal_output_chunk"
            | "plan_update"
            | "plan_removed"
            | "compaction_update",
        ) => true,
        _ => false,
    }
}
