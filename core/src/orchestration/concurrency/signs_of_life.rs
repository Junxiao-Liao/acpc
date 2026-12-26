use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;
use tokio::sync::watch;
use tokio::time::Instant;

#[derive(Clone)]
pub(crate) struct SignsOfLife {
    last: watch::Sender<Instant>,
    leader: Option<Arc<LeaderOfWorker>>,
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
            leader: None,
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

    pub(crate) fn follow(&self, update: &Value) {
        if is_progress_update(update) {
            self.show();
        }
    }

    pub(crate) async fn missing_for(&self, limit: Duration, waits_for_others: impl Fn() -> bool) {
        loop {
            let left = limit.saturating_sub(self.last.borrow().elapsed());
            if left.is_zero() {
                let runs_workers = self.last.receiver_count() > 0;
                if !runs_workers && !waits_for_others() {
                    return;
                }
                self.show();
            }
            tokio::time::sleep(left).await;
        }
    }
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
