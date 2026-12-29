use acpc_core::local_events::branch::BranchPoint;
use acpc_core::local_events::conversation_tree::{
    ConversationTree, LeadEntry, LeadEntryKind, PartPosition, TreePart,
};
use rust_i18n::t;
use uuid::Uuid;

use crate::strings::overlays;
use crate::tui_app::render::tools::{tool_failed, tool_heading, tool_title_row};
use crate::tui_app::state::state_events::{decision_text, form_outcome_text};
use crate::tui_app::state::{ToolCall, on_one_line};
use crate::tui_app::text_sanitize::sanitize_terminal_text;
use crate::tui_app::tool_detail::tool_status_is_active;
use crate::tui_app::worker_tree::report_without_worker_name;
use crate::worker_status::WorkerStatus;

const LONGEST_SUMMARY: usize = 300;

pub(crate) type RowId = (Uuid, i64);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TreeRowKind {
    User,
    Answer,
    Tool,
    Worker,
    Thought,
    Decision,
}

impl TreeRowKind {
    pub(super) fn role(self) -> &'static str {
        match self {
            Self::User => overlays::TREE_ROLE_USER,
            Self::Answer => overlays::TREE_ROLE_AGENT,
            Self::Tool => overlays::TREE_ROLE_TOOL,
            Self::Worker => overlays::TREE_ROLE_WORKER,
            Self::Thought => overlays::TREE_ROLE_THOUGHT,
            Self::Decision => overlays::TREE_ROLE_DECISION,
        }
    }

    pub(super) const fn has_heading(self) -> bool {
        matches!(self, Self::Tool | Self::Worker)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum TreeChoice {
    StayHere,
    OpenBranch(Uuid),
    EditAgain { point: BranchPoint, text: String },
    ContinueAfter(BranchPoint),
    Unavailable(&'static str),
}

#[derive(Clone)]
pub(crate) struct TreeNode {
    pub id: RowId,
    pub parent: Option<usize>,
    pub kind: TreeRowKind,
    pub state: Option<WorkerStatus>,
    pub summary: String,
    pub preview: String,
    pub searchable: String,
    pub choice: TreeChoice,
    pub is_shown_end: bool,
    pub last_activity_ms: i64,
    last_seq: i64,
}

struct Content {
    kind: TreeRowKind,
    state: Option<WorkerStatus>,
    summary: String,
    preview: String,
    unavailable: Option<&'static str>,
}

pub(super) fn tree_nodes(tree: &ConversationTree, entries: &[Vec<LeadEntry>]) -> Vec<TreeNode> {
    let mut nodes: Vec<TreeNode> = Vec::new();
    let mut rows_of_parts: Vec<std::ops::Range<usize>> = Vec::new();
    for (index, part) in tree.parts.iter().enumerate() {
        let start = nodes.len();
        let parent = part
            .parent
            .and_then(|position| node_at(position, &nodes, &rows_of_parts));
        nodes.push(prompt_node(part, parent));
        let entries = entries.get(index).map_or_default(Vec::as_slice);
        for (place, entry) in entries.iter().enumerate() {
            let is_last = place + 1 == entries.len();
            let node = entry_node(part, entry, nodes.len() - 1, is_last);
            nodes.push(node);
        }
        rows_of_parts.push(start..nodes.len());
    }
    mark_ends(tree, &mut nodes, &rows_of_parts);
    nodes
}

fn node_at(
    position: PartPosition,
    nodes: &[TreeNode],
    rows_of_parts: &[std::ops::Range<usize>],
) -> Option<usize> {
    let rows = rows_of_parts.get(position.part)?.clone();
    let latest = nodes
        .get(rows.clone())?
        .iter()
        .rposition(|node| node.last_seq <= position.after_seq);
    Some(rows.start + latest.unwrap_or(0))
}

fn mark_ends(
    tree: &ConversationTree,
    nodes: &mut [TreeNode],
    rows_of_parts: &[std::ops::Range<usize>],
) {
    let mut is_leaf = vec![true; nodes.len()];
    for parent in nodes.iter().filter_map(|node| node.parent) {
        if let Some(leaf) = is_leaf.get_mut(parent) {
            *leaf = false;
        }
    }
    for end in &tree.ends {
        let Some(index) = node_at(end.at, nodes, rows_of_parts) else {
            continue;
        };
        let is_leaf = is_leaf.get(index).copied().unwrap_or_default();
        let Some(node) = nodes.get_mut(index) else {
            continue;
        };
        let is_latest = end.last_activity_ms >= node.last_activity_ms;
        node.last_activity_ms = node.last_activity_ms.max(end.last_activity_ms);
        if is_leaf && is_latest && node.kind != TreeRowKind::User {
            node.choice = TreeChoice::OpenBranch(end.session);
        }
    }
    let shown = tree
        .shown
        .and_then(|shown| node_at(shown, nodes, rows_of_parts));
    if let Some(node) = shown.and_then(|index| nodes.get_mut(index)) {
        node.is_shown_end = true;
        if node.kind != TreeRowKind::User {
            node.choice = TreeChoice::StayHere;
        }
    }
    for index in (0..nodes.len()).rev() {
        let Some((parent, activity)) = nodes
            .get(index)
            .and_then(|node| Some((node.parent?, node.last_activity_ms)))
        else {
            continue;
        };
        if let Some(parent) = nodes.get_mut(parent) {
            parent.last_activity_ms = parent.last_activity_ms.max(activity);
        }
    }
}

fn prompt_node(part: &TreePart, parent: Option<usize>) -> TreeNode {
    let content = said(TreeRowKind::User, &part.prompt);
    let choice = TreeChoice::EditAgain {
        point: BranchPoint {
            session: part.owner,
            up_to_seq: part.first_seq - 1,
        },
        text: part.prompt.clone(),
    };
    node_of(
        (part.owner, part.first_seq),
        part.first_seq,
        parent,
        content,
        choice,
    )
}

fn entry_node(part: &TreePart, entry: &LeadEntry, previous: usize, is_last: bool) -> TreeNode {
    let content = content_of(&entry.kind);
    let choice = match content.unavailable {
        Some(reason) => TreeChoice::Unavailable(reason),
        None => TreeChoice::ContinueAfter(BranchPoint {
            session: part.owner,
            up_to_seq: if is_last {
                part.last_seq
            } else {
                entry.last_seq
            },
        }),
    };
    node_of(
        (part.owner, entry.first_seq),
        entry.last_seq,
        Some(previous),
        content,
        choice,
    )
}

fn node_of(
    id: RowId,
    last_seq: i64,
    parent: Option<usize>,
    content: Content,
    choice: TreeChoice,
) -> TreeNode {
    let Content {
        kind,
        state,
        summary,
        preview,
        ..
    } = content;
    TreeNode {
        id,
        parent,
        kind,
        state,
        searchable: format!("{} {summary} {preview}", t!(kind.role())).to_lowercase(),
        summary,
        preview,
        choice,
        is_shown_end: false,
        last_activity_ms: 0,
        last_seq,
    }
}

fn content_of(entry: &LeadEntryKind) -> Content {
    match entry {
        LeadEntryKind::Answer { text, .. } => said(TreeRowKind::Answer, text),
        LeadEntryKind::Thought { text, .. } => Content {
            unavailable: Some(overlays::TREE_TURN_GOES_ON),
            ..said(TreeRowKind::Thought, text)
        },
        LeadEntryKind::Tool { call } => tool_content(&ToolCall::from_update(call)),
        LeadEntryKind::WorkerMessage {
            worker,
            text,
            stop_reason,
        } => {
            let content = said(TreeRowKind::Worker, text);
            let first_line = report_without_worker_name(&content.summary, worker);
            Content {
                state: stop_reason
                    .as_deref()
                    .map(|reason| WorkerStatus::from_state("idle", Some(reason))),
                summary: format!("{worker}: {first_line}"),
                ..content
            }
        }
        LeadEntryKind::Permission { subject, decision } => {
            decided(&format!("{} · {subject}", decision_text(*decision, false)))
        }
        LeadEntryKind::Question { subject, outcome } => {
            decided(&form_outcome_text(outcome, subject))
        }
    }
}

fn decided(text: &str) -> Content {
    Content {
        unavailable: Some(overlays::TREE_TURN_GOES_ON),
        ..said(TreeRowKind::Decision, text)
    }
}

fn said(kind: TreeRowKind, text: &str) -> Content {
    let text = sanitize_terminal_text(text);
    let line = on_one_line(&text);
    Content {
        kind,
        state: None,
        summary: line.chars().take(LONGEST_SUMMARY).collect(),
        preview: text,
        unavailable: None,
    }
}

fn tool_content(call: &ToolCall) -> Content {
    let is_running = tool_status_is_active(&call.status);
    let state = match call.status.as_str() {
        _ if is_running => WorkerStatus::Waiting,
        _ if tool_failed(call) => WorkerStatus::Failed,
        "cancelled" => WorkerStatus::Cancelled,
        _ => WorkerStatus::Done,
    };
    let output = sanitize_terminal_text(&call.output);
    Content {
        kind: TreeRowKind::Tool,
        state: Some(state),
        summary: tool_title_row(call, LONGEST_SUMMARY),
        preview: format!("{}\n{output}", tool_heading(call)),
        unavailable: is_running.then_some(overlays::TREE_TOOL_NOT_FINISHED),
    }
}
