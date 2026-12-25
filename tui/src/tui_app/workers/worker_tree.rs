use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::time::Instant;

use rust_i18n::t;

use crate::strings::app;

pub(crate) type WorkerKey = (String, u64, String);

pub(crate) const MAX_WORKER_MESSAGES: usize = 64;
pub(crate) const MAX_WORKER_ACTIVITY: usize = 96;
pub(crate) const MAX_WORKER_TEXT_CHARS: usize = 4096;

pub(crate) fn worker_key(parent_session_id: &str, spawn_seq: u64, session_id: &str) -> WorkerKey {
    (
        parent_session_id.to_owned(),
        spawn_seq,
        session_id.to_owned(),
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WorkerStatus {
    Running,
    Queued,
    Waiting,
    Done,
    Failed,
    Cancelled,
}

impl WorkerStatus {
    pub(crate) fn from_state(state: &str, stop_reason: Option<&str>) -> Self {
        if state == "running" {
            return Self::Running;
        }
        if state == "queued" {
            return Self::Queued;
        }
        match stop_reason {
            _ if matches!(state, "waiting" | "pending") => Self::Waiting,
            Some("cancelled") => Self::Cancelled,
            Some("end_turn") | Some("completed") | Some("done") => Self::Done,
            Some(_) => Self::Failed,
            None if state == "idle" => Self::Done,
            None => Self::Waiting,
        }
    }

    pub(crate) fn label(self) -> std::borrow::Cow<'static, str> {
        match self {
            Self::Running => t!(app::WORKER_STATUS_RUNNING),
            Self::Queued => t!(app::WORKER_STATUS_QUEUED),
            Self::Waiting => t!(app::WORKER_STATUS_WAITING),
            Self::Done => t!(app::WORKER_STATUS_DONE),
            Self::Failed => t!(app::WORKER_STATUS_FAILED),
            Self::Cancelled => t!(app::WORKER_STATUS_CANCELLED),
        }
    }

    pub(crate) fn glyph(self) -> &'static str {
        match self {
            Self::Running => "●",
            Self::Queued | Self::Waiting => "◌",
            Self::Done => "✓",
            Self::Failed => "×",
            Self::Cancelled => "⊘",
        }
    }

    pub(crate) fn terminal(self) -> bool {
        matches!(self, Self::Done | Self::Failed | Self::Cancelled)
    }
}

#[derive(Clone, Default)]
pub(crate) struct WorkerUsage {
    pub used: Option<u64>,
    pub size: Option<u64>,
    pub cost_amount: Option<f64>,
    pub cost_currency: String,
    pub partial_cost: bool,
}

impl WorkerUsage {
    pub(crate) fn label(&self) -> String {
        let mut parts = Vec::new();
        if let (Some(used), Some(size)) = (self.used, self.size) {
            parts.push(t!(app::USAGE_CTX_RATIO, used = used, size = size).into_owned());
        } else if let Some(used) = self.used {
            parts.push(t!(app::USAGE_CTX, used = used).into_owned());
        }
        if let Some(amount) = self.cost_amount {
            let currency = if self.cost_currency.is_empty() {
                "USD"
            } else {
                self.cost_currency.as_str()
            };
            let partial = if self.partial_cost { "~" } else { "" };
            parts.push(format!("{partial}{amount:.4} {currency}"));
        }
        parts.join(" · ")
    }

    pub(crate) fn compact_label(&self) -> String {
        let mut parts = Vec::new();
        if let (Some(used), Some(size)) = (self.used, self.size) {
            parts.push(format!("{used}/{size}"));
        } else if let Some(used) = self.used {
            parts.push(t!(app::USAGE_CTX, used = used).into_owned());
        }
        if let Some(amount) = self.cost_amount {
            let currency = if self.cost_currency.is_empty() {
                "USD"
            } else {
                self.cost_currency.as_str()
            };
            let partial = if self.partial_cost { "~" } else { "" };
            parts.push(format!("{partial}{amount:.3} {currency}"));
        }
        parts.join(" · ")
    }
}

#[derive(Clone)]
pub(crate) struct WorkerMessage {
    pub dispatched: bool,
    pub text: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum WorkerTextKind {
    Thought,
    Output,
    Plan,
}

#[derive(Clone)]
pub(crate) enum WorkerActivity {
    Tool {
        call_id: String,
        title: String,
        status: String,
    },
    Text {
        kind: WorkerTextKind,
        message_id: String,
        text: String,
    },
}

#[derive(Clone)]
pub(crate) struct WorkerNode {
    pub session_id: String,
    pub parent_session_id: String,
    pub spawn_seq: u64,
    pub tier: String,
    pub name: String,
    pub title: String,
    pub cwd: String,
    pub harness_id: Option<String>,
    pub model_id: Option<String>,
    pub effort: Option<String>,
    pub status: WorkerStatus,
    pub stop_reason: Option<String>,
    pub awaited_slot: Option<String>,
    pub task: String,
    pub report: String,
    pub error: String,
    pub warning: String,
    pub summary: String,
    pub messages: VecDeque<WorkerMessage>,
    pub activity: VecDeque<WorkerActivity>,
    pub current_tool: String,
    pub tool_count: usize,
    pub usage: WorkerUsage,
    pub elapsed_ms: Option<u64>,
    pub started_at: Option<Instant>,
    pub finished_at: Option<Instant>,
}

impl WorkerNode {
    pub(crate) fn new(parent_session_id: &str, spawn_seq: u64, session_id: &str) -> Self {
        Self {
            session_id: session_id.to_owned(),
            parent_session_id: parent_session_id.to_owned(),
            spawn_seq,
            tier: "worker".to_owned(),
            name: session_id.to_owned(),
            title: session_id.to_owned(),
            cwd: String::new(),
            harness_id: None,
            model_id: None,
            effort: None,
            status: WorkerStatus::Waiting,
            stop_reason: None,
            awaited_slot: None,
            task: String::new(),
            report: String::new(),
            error: String::new(),
            warning: String::new(),
            summary: String::new(),
            messages: VecDeque::new(),
            activity: VecDeque::new(),
            current_tool: String::new(),
            tool_count: 0,
            usage: WorkerUsage::default(),
            elapsed_ms: None,
            started_at: None,
            finished_at: None,
        }
    }

    pub(crate) fn key(&self) -> WorkerKey {
        worker_key(&self.parent_session_id, self.spawn_seq, &self.session_id)
    }

    pub(crate) fn push_message(&mut self, dispatched: bool, text: &str) {
        let text = bounded_text(text);
        if text.is_empty() {
            return;
        }
        self.messages.push_back(WorkerMessage { dispatched, text });
        while self.messages.len() > MAX_WORKER_MESSAGES {
            self.messages.pop_front();
        }
    }

    pub(crate) fn push_text_activity(
        &mut self,
        kind: WorkerTextKind,
        message_id: &str,
        text: &str,
        replace: bool,
    ) {
        if text.is_empty() && !replace {
            return;
        }
        let index = self
            .activity
            .iter()
            .rposition(|item| matches!(item, WorkerActivity::Text { kind: item_kind, message_id: id, .. } if *item_kind == kind && (message_id.is_empty() || id == message_id)));
        if let Some(index) = index {
            if let Some(WorkerActivity::Text { text: existing, .. }) = self.activity.get_mut(index)
            {
                if replace {
                    *existing = bounded_text(text);
                } else {
                    let mut combined = std::mem::take(existing);
                    combined.push_str(text);
                    *existing = bounded_text(&combined);
                }
            }
        } else if !text.is_empty() {
            self.push_activity(WorkerActivity::Text {
                kind,
                message_id: message_id.to_owned(),
                text: bounded_text(text),
            });
        }
    }

    pub(crate) fn remove_text_activity(&mut self, kind: WorkerTextKind, message_id: &str) {
        self.activity.retain(|item| {
            !matches!(item, WorkerActivity::Text { kind: item_kind, message_id: id, .. } if *item_kind == kind && id == message_id)
        });
    }

    pub(crate) fn upsert_tool(&mut self, call_id: &str, title: &str, status: &str) {
        let index = self
            .activity
            .iter()
            .rposition(|item| matches!(item, WorkerActivity::Tool { call_id: id, .. } if !call_id.is_empty() && id == call_id));
        if let Some(index) = index {
            if let Some(WorkerActivity::Tool {
                title: existing_title,
                status: existing_status,
                ..
            }) = self.activity.get_mut(index)
            {
                if !title.is_empty() && title != "tool" {
                    *existing_title = title.to_owned();
                }
                *existing_status = status.to_owned();
            }
        } else {
            self.tool_count = self.tool_count.saturating_add(1);
            self.push_activity(WorkerActivity::Tool {
                call_id: call_id.to_owned(),
                title: title.to_owned(),
                status: status.to_owned(),
            });
        }
        if matches!(status, "running" | "in_progress" | "pending") {
            self.current_tool = title.to_owned();
        } else if self.current_tool == title {
            self.current_tool.clear();
        }
    }

    pub(crate) fn remove_tool(&mut self, call_id: &str) {
        self.activity.retain(|item| {
            !matches!(item, WorkerActivity::Tool { call_id: id, .. } if !call_id.is_empty() && id == call_id)
        });
    }

    pub(crate) fn push_activity(&mut self, item: WorkerActivity) {
        self.activity.push_back(item);
        while self.activity.len() > MAX_WORKER_ACTIVITY {
            self.activity.pop_front();
        }
    }

    pub(crate) fn latest_activity_label(&self) -> String {
        if !self.current_tool.is_empty() {
            return self.current_tool.clone();
        }
        for item in self.activity.iter().rev() {
            match item {
                WorkerActivity::Tool { title, status, .. } => {
                    if matches!(status.as_str(), "running" | "in_progress" | "pending") {
                        return title.clone();
                    }
                }
                WorkerActivity::Text {
                    kind: WorkerTextKind::Thought,
                    ..
                } => {
                    if self.status == WorkerStatus::Running {
                        return t!(app::THINKING_STREAMING).into_owned();
                    }
                }
                WorkerActivity::Text { text, .. } => {
                    let label = first_nonempty_line(text);
                    if !label.is_empty() {
                        return label;
                    }
                }
            }
        }
        if !self.summary.is_empty() {
            return first_nonempty_line(&self.summary);
        }
        first_nonempty_line(&self.task)
    }

    pub(crate) fn elapsed_label(&self) -> String {
        if self.status.terminal()
            && let Some(elapsed_ms) = self.elapsed_ms
        {
            return elapsed_ms_label(elapsed_ms);
        }
        let Some(started) = self
            .started_at
            .filter(|_| self.status != WorkerStatus::Queued)
        else {
            return String::new();
        };
        let end = self.finished_at.unwrap_or_else(Instant::now);
        elapsed_ms_label(end.saturating_duration_since(started).as_millis() as u64)
    }
}

pub(crate) fn elapsed_ms_label(elapsed_ms: u64) -> String {
    if elapsed_ms < 1_000 {
        return t!(app::DURATION_MS, ms = elapsed_ms).into_owned();
    }
    if elapsed_ms < 10_000 {
        let tenths = elapsed_ms / 100;
        let seconds = tenths / 10;
        let fraction = tenths % 10;
        if fraction == 0 {
            return t!(app::DURATION_SECONDS, seconds = seconds).into_owned();
        }
        return t!(
            app::DURATION_SECONDS_TENTHS,
            seconds = seconds,
            fraction = fraction
        )
        .into_owned();
    }
    t!(app::DURATION_SECONDS, seconds = elapsed_ms / 1000).into_owned()
}

pub(crate) fn worker_error_detail(node: &WorkerNode) -> String {
    let explicit = node.error.trim();
    if !explicit.is_empty() {
        return explicit.to_owned();
    }
    if node.status != WorkerStatus::Failed {
        return String::new();
    }
    worker_failure_detail_from_report(&node.report, &node.name)
}

pub(crate) fn worker_failure_detail_from_report(report: &str, worker_name: &str) -> String {
    let report = report.trim();
    if report.is_empty() {
        return String::new();
    }
    let prefixes = [
        format!("worker '{worker_name}' failed: "),
        format!("child '{worker_name}' failed to start within 60s: "),
        format!("child '{worker_name}' failed to start: "),
    ];
    for prefix in prefixes {
        if let Some(detail) = report.strip_prefix(&prefix) {
            let detail = detail.trim();
            if !detail.is_empty() {
                return detail.to_owned();
            }
        }
    }
    report.to_owned()
}

pub(crate) fn worker_tree_keys(
    workers: &BTreeMap<WorkerKey, WorkerNode>,
    root_session_id: &str,
    position: impl Fn(&WorkerNode) -> u8,
) -> Vec<WorkerKey> {
    let mut children: BTreeMap<String, Vec<WorkerKey>> = BTreeMap::new();
    for key in workers.keys() {
        children.entry(key.0.clone()).or_default().push(key.clone());
    }
    for keys in children.values_mut() {
        keys.sort_by_key(|key| {
            (
                workers.get(key).map_or(u8::MAX, &position),
                key.1,
                key.2.clone(),
            )
        });
    }
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    visit_worker_children(root_session_id, &children, &mut seen, &mut out);
    for key in workers.keys() {
        if !seen.contains(key) {
            visit_worker_key(key, &children, &mut seen, &mut out);
        }
    }
    out
}

fn visit_worker_children(
    parent: &str,
    children: &BTreeMap<String, Vec<WorkerKey>>,
    seen: &mut BTreeSet<WorkerKey>,
    out: &mut Vec<WorkerKey>,
) {
    let Some(keys) = children.get(parent) else {
        return;
    };
    for key in keys {
        visit_worker_key(key, children, seen, out);
    }
}

fn visit_worker_key(
    key: &WorkerKey,
    children: &BTreeMap<String, Vec<WorkerKey>>,
    seen: &mut BTreeSet<WorkerKey>,
    out: &mut Vec<WorkerKey>,
) {
    if !seen.insert(key.clone()) {
        return;
    }
    out.push(key.clone());
    visit_worker_children(&key.2, children, seen, out);
}

pub(crate) fn first_nonempty_line(text: &str) -> String {
    text.lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("")
        .to_owned()
}

pub(crate) fn bounded_text(text: &str) -> String {
    let filtered = text
        .chars()
        .filter(|character| !character.is_control() || matches!(character, '\n' | '\t'))
        .take(MAX_WORKER_TEXT_CHARS + 1)
        .collect::<Vec<_>>();
    if filtered.len() > MAX_WORKER_TEXT_CHARS {
        let kept = filtered
            .iter()
            .take(MAX_WORKER_TEXT_CHARS)
            .collect::<String>();
        format!(
            "{kept}\n{}",
            t!(app::TRUNCATED_DISPLAY_CAP, max = MAX_WORKER_TEXT_CHARS)
        )
    } else {
        filtered.into_iter().collect()
    }
}
