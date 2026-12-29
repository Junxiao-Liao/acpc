use std::collections::BTreeSet;

use super::tree_nodes::{RowId, TreeNode, TreeRowKind};
use crate::strings::overlays;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum TreeFilter {
    #[default]
    Default,
    Messages,
    User,
    All,
}

impl TreeFilter {
    pub(super) const ALL: [Self; 4] = [Self::Default, Self::Messages, Self::User, Self::All];

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Default => overlays::TREE_FILTER_DEFAULT,
            Self::Messages => overlays::TREE_FILTER_MESSAGES,
            Self::User => overlays::TREE_FILTER_USER,
            Self::All => overlays::TREE_FILTER_ALL,
        }
    }

    pub(super) fn after(self, steps: usize) -> Self {
        let place = Self::ALL.iter().position(|filter| *filter == self);
        let next = (place.unwrap_or(0) + steps) % Self::ALL.len();
        Self::ALL.get(next).copied().unwrap_or_default()
    }

    fn shows(self, kind: TreeRowKind) -> bool {
        match self {
            Self::Default => !matches!(kind, TreeRowKind::Thought | TreeRowKind::Decision),
            Self::Messages => matches!(kind, TreeRowKind::User | TreeRowKind::Answer),
            Self::User => kind == TreeRowKind::User,
            Self::All => true,
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct TreeRow {
    pub node: usize,
    pub gutters: Vec<bool>,
    pub branch_is_last: Option<bool>,
    pub is_on_shown_branch: bool,
    pub ends_branch: bool,
    pub is_here: bool,
    pub is_foldable: bool,
    pub is_folded: bool,
}

struct WaitingRow {
    node: usize,
    gutters: Vec<bool>,
    branch_is_last: Option<bool>,
}

pub(super) fn visible_rows(
    nodes: &[TreeNode],
    filter: TreeFilter,
    search: &str,
    folded: &BTreeSet<RowId>,
) -> Vec<TreeRow> {
    let search = search.trim().to_lowercase();
    let is_visible =
        |node: &TreeNode| filter.shows(node.kind) && node.searchable.contains(search.as_str());
    let shown_branch = shown_branch(nodes);
    let on_shown_branch = |node: usize| shown_branch.get(node).copied().unwrap_or_default();
    let (roots, mut children) = visible_children(nodes, is_visible);
    let mut rows = Vec::new();
    let mut waiting = siblings_from_last(roots, &[], on_shown_branch);
    while let Some(row) = waiting.pop() {
        let Some(node) = nodes.get(row.node) else {
            continue;
        };
        let below = children.get_mut(row.node).map_or_default(std::mem::take);
        let is_foldable = !below.is_empty();
        let is_folded = is_foldable && folded.contains(&node.id);
        let is_on_shown_branch = on_shown_branch(row.node);
        let goes_on = !is_folded && below.iter().any(|child| on_shown_branch(*child));
        if !is_folded {
            let own_gutter = row.branch_is_last.map(|is_last| !is_last);
            let gutters: Vec<bool> = row.gutters.iter().copied().chain(own_gutter).collect();
            waiting.extend(siblings_from_last(below, &gutters, on_shown_branch));
        }
        rows.push(TreeRow {
            node: row.node,
            gutters: row.gutters,
            branch_is_last: row.branch_is_last,
            is_on_shown_branch,
            ends_branch: !is_foldable || is_folded,
            is_here: is_on_shown_branch && !goes_on,
            is_foldable,
            is_folded,
        });
    }
    rows
}

fn siblings_from_last(
    mut siblings: Vec<usize>,
    gutters: &[bool],
    on_shown_branch: impl Fn(usize) -> bool,
) -> Vec<WaitingRow> {
    let is_branching = siblings.len() > 1;
    siblings.sort_by_key(|node| !on_shown_branch(*node));
    siblings
        .into_iter()
        .rev()
        .enumerate()
        .map(|(from_last, node)| WaitingRow {
            node,
            gutters: gutters.to_vec(),
            branch_is_last: is_branching.then_some(from_last == 0),
        })
        .collect()
}

fn visible_children(
    nodes: &[TreeNode],
    is_visible: impl Fn(&TreeNode) -> bool,
) -> (Vec<usize>, Vec<Vec<usize>>) {
    let mut roots = Vec::new();
    let mut children = vec![Vec::new(); nodes.len()];
    let mut nearest_visible: Vec<Option<usize>> = Vec::with_capacity(nodes.len());
    for (index, node) in nodes.iter().enumerate() {
        let above = node
            .parent
            .and_then(|parent| nearest_visible.get(parent).copied().flatten());
        let visible = is_visible(node);
        if visible {
            match above.and_then(|parent| children.get_mut(parent)) {
                Some(siblings) => siblings.push(index),
                None => roots.push(index),
            }
        }
        nearest_visible.push(if visible { Some(index) } else { above });
    }
    (roots, children)
}

fn shown_branch(nodes: &[TreeNode]) -> Vec<bool> {
    let mut on_branch = vec![false; nodes.len()];
    let shown_end = nodes.iter().position(|node| node.is_shown_end);
    let parent_of = |node: &usize| nodes.get(*node)?.parent;
    for node in std::iter::successors(shown_end, parent_of) {
        if let Some(mark) = on_branch.get_mut(node) {
            *mark = true;
        }
    }
    on_branch
}
