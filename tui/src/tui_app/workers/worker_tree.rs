use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::time::{Duration, Instant};

use acpc_core::orchestration::OMISSION_MARKER;
use rust_i18n::t;

use crate::strings::app;
use crate::tui_app::state::{ToolCall, Usage};
use crate::tui_app::tool_detail::tool_status_is_active;
use crate::worker_status::WorkerStatus;

pub(crate) type WorkerKey = (String, u64, String);

const LONGEST_ACTIVITY: usize = 5_000;

pub(crate) fn worker_key(parent_session_id: &str, spawn_seq: u64, session_id: &str) -> WorkerKey {
    (
        parent_session_id.to_owned(),
        spawn_seq,
        session_id.to_owned(),
    )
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
    Tool(Box<ToolCall>),
    Text {
        kind: WorkerTextKind,
        message_id: String,
        text: String,
    },
}

const SHORTEST_SHOWN_IDLE_TIME: Duration = Duration::from_secs(30);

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
    pub messages: Vec<WorkerMessage>,
    pub activity: VecDeque<WorkerActivity>,
    pub earlier_activity: usize,
    pub usage: Usage,
    pub elapsed_ms: Option<u64>,
    pub started_at: Option<Instant>,
    pub finished_at: Option<Instant>,
    pub last_progress_at: Option<Instant>,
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
            messages: Vec::new(),
            activity: VecDeque::new(),
            earlier_activity: 0,
            usage: Usage::default(),
            elapsed_ms: None,
            started_at: None,
            finished_at: None,
            last_progress_at: None,
        }
    }

    pub(crate) fn key(&self) -> WorkerKey {
        worker_key(&self.parent_session_id, self.spawn_seq, &self.session_id)
    }

    pub(crate) fn push_message(&mut self, dispatched: bool, text: String) {
        if text.is_empty() {
            return;
        }
        self.messages.push(WorkerMessage { dispatched, text });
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
        let continues = |item: &WorkerActivity| matches!(item, WorkerActivity::Text { kind: item_kind, message_id: id, .. } if *item_kind == kind && id == message_id);
        let index = if message_id.is_empty() {
            let last = self.activity.len().checked_sub(1);
            last.filter(|_| self.activity.back().is_some_and(continues))
        } else {
            self.activity.iter().rposition(continues)
        };
        if let Some(index) = index {
            if let Some(WorkerActivity::Text { text: existing, .. }) = self.activity.get_mut(index)
            {
                if replace {
                    existing.clear();
                }
                existing.push_str(&without_control_characters(text));
            }
        } else if !text.is_empty() {
            self.push_activity(WorkerActivity::Text {
                kind,
                message_id: message_id.to_owned(),
                text: without_control_characters(text),
            });
        }
    }

    pub(crate) fn remove_text_activity(&mut self, kind: WorkerTextKind, message_id: &str) {
        self.activity.retain(|item| {
            !matches!(item, WorkerActivity::Text { kind: item_kind, message_id: id, .. } if *item_kind == kind && id == message_id)
        });
    }

    pub(crate) fn tool_call_mut(&mut self, call_id: &str) -> Option<&mut ToolCall> {
        self.activity.iter_mut().rev().find_map(|item| match item {
            WorkerActivity::Tool(call) if call.call_id == call_id => Some(&mut **call),
            _ => None,
        })
    }

    pub(crate) fn remove_tool(&mut self, call_id: &str) {
        self.activity
            .retain(|item| !matches!(item, WorkerActivity::Tool(call) if call.call_id == call_id));
    }

    pub(crate) fn stop_running_tools(&mut self) {
        for item in &mut self.activity {
            if let WorkerActivity::Tool(call) = item {
                call.stop_if_running();
            }
        }
    }

    pub(crate) fn push_activity(&mut self, item: WorkerActivity) {
        self.activity.push_back(item);
        if self.activity.len() > LONGEST_ACTIVITY {
            self.activity.pop_front();
            self.earlier_activity += 1;
        }
    }

    pub(crate) fn latest_activity_label(&self) -> String {
        let running_tool = self.activity.iter().rev().find_map(|item| match item {
            WorkerActivity::Tool(call) if tool_status_is_active(&call.status) => Some(&call.title),
            _ => None,
        });
        if let Some(title) = running_tool.filter(|_| !self.status.terminal()) {
            return title.clone();
        }
        for item in self.activity.iter().rev() {
            match item {
                WorkerActivity::Tool(_) => {}
                WorkerActivity::Text {
                    kind: WorkerTextKind::Thought,
                    ..
                } => {
                    if self.status == WorkerStatus::Running {
                        return t!(app::THINKING_STREAMING).into_owned();
                    }
                }
                WorkerActivity::Text { text, .. } => {
                    let label = last_nonempty_line(text);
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

    pub(crate) fn idle_label(&self) -> Option<String> {
        let idle = self
            .last_progress_at
            .filter(|_| self.status == WorkerStatus::Running)?
            .elapsed();
        (idle >= SHORTEST_SHOWN_IDLE_TIME).then(|| {
            let seconds = idle.as_secs();
            match seconds / 60 {
                0 => t!(app::WORKER_IDLE_SECONDS, seconds = seconds),
                minutes => t!(
                    app::WORKER_IDLE_MINUTES,
                    minutes = minutes,
                    seconds = seconds % 60
                ),
            }
            .into_owned()
        })
    }

    pub(crate) fn whole_report<'a>(&'a self, report: &'a str) -> &'a str {
        let Some(end) = report.strip_prefix(OMISSION_MARKER).map(without_gaps) else {
            return report;
        };
        let messages = self.activity.iter().rev().filter_map(|item| match item {
            WorkerActivity::Text {
                kind: WorkerTextKind::Output,
                text,
                ..
            } => Some(text.as_str()),
            _ => None,
        });
        messages
            .into_iter()
            .find(|message| without_gaps(message).ends_with(&end))
            .unwrap_or(report)
    }

    pub(crate) fn elapsed_label(&self) -> String {
        if self.status.terminal()
            && let Some(elapsed_ms) = self.elapsed_ms
        {
            return if elapsed_ms == 0 {
                String::new()
            } else {
                elapsed_ms_label(elapsed_ms)
            };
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
    let sessions: BTreeSet<&str> = workers.keys().map(|key| key.2.as_str()).collect();
    let other_roots = children
        .keys()
        .map(String::as_str)
        .filter(|parent| *parent != root_session_id && !sessions.contains(parent));
    for root in std::iter::once(root_session_id).chain(other_roots) {
        visit_worker_children(root, &children, &mut seen, &mut out);
    }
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

fn without_gaps(text: &str) -> String {
    text.split_whitespace().collect()
}

fn last_nonempty_line(text: &str) -> String {
    text.lines()
        .rev()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("")
        .to_owned()
}

pub(crate) fn without_control_characters(text: &str) -> String {
    text.chars().filter(shown_character).collect()
}

fn shown_character(character: &char) -> bool {
    !character.is_control() || matches!(character, '\n' | '\t')
}
