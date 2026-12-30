use std::collections::BTreeSet;
use std::sync::Arc;

use acpc_core::local_events::conversation_tree::{ConversationTree, LeadEntry};
use tokio_util::sync::DropGuard;
use uuid::Uuid;

use super::tree_nodes::{RowId, TreeNode, tree_nodes};
use super::tree_rows::{TreeFilter, TreeRow, visible_rows};
use crate::tui_app::text_input::TextInput;

#[derive(Clone)]
pub(crate) struct TreeView {
    pub request: Uuid,
    pub is_loading: bool,
    pub nodes: Vec<TreeNode>,
    pub rows: Vec<TreeRow>,
    pub selected: usize,
    pub scroll: usize,
    pub follows_selection: bool,
    pub filter: TreeFilter,
    pub filter_focused: bool,
    pub search: TextInput,
    tree: ConversationTree,
    entries: Vec<Vec<LeadEntry>>,
    folded: BTreeSet<RowId>,
    was_moved: bool,
    _stops_loading: Arc<DropGuard>,
}

impl TreeView {
    pub(super) fn loading(request: Uuid, stops_loading: Arc<DropGuard>) -> Self {
        Self {
            request,
            is_loading: true,
            nodes: Vec::new(),
            rows: Vec::new(),
            selected: 0,
            scroll: 0,
            follows_selection: true,
            filter: TreeFilter::default(),
            filter_focused: false,
            search: TextInput::default(),
            tree: ConversationTree::default(),
            entries: Vec::new(),
            folded: BTreeSet::new(),
            was_moved: false,
            _stops_loading: stops_loading,
        }
    }

    pub(super) fn show_parts(&mut self, tree: ConversationTree) {
        self.entries = vec![Vec::new(); tree.parts.len()];
        self.tree = tree;
        self.rebuild_nodes();
    }

    pub(super) fn add_entries(&mut self, loaded: Vec<(usize, Vec<LeadEntry>)>) {
        for (part, entries) in loaded {
            if let Some(slot) = self.entries.get_mut(part) {
                *slot = entries;
            }
        }
        self.rebuild_nodes();
    }

    fn rebuild_nodes(&mut self) {
        let selected = self.selected_node().map(|node| node.id);
        self.nodes = tree_nodes(&self.tree, &self.entries);
        self.rebuild_rows(selected.filter(|_| self.was_moved));
    }

    pub(super) fn change_rows(&mut self, change: impl FnOnce(&mut Self)) {
        let selected = self.selected_node().map(|node| node.id);
        change(self);
        self.follows_selection = true;
        self.rebuild_rows(selected);
    }

    fn rebuild_rows(&mut self, selected: Option<RowId>) {
        self.rows = visible_rows(&self.nodes, self.filter, self.search.value(), &self.folded);
        self.selected = selected
            .and_then(|id| self.nodes.iter().position(|node| node.id == id))
            .and_then(|node| self.row_showing(node))
            .or_else(|| self.rows.iter().position(|row| row.is_here))
            .unwrap_or_else(|| self.rows.len().saturating_sub(1));
    }

    fn row_showing(&self, node: usize) -> Option<usize> {
        let parent_of = |node: &usize| self.nodes.get(*node)?.parent;
        std::iter::successors(Some(node), parent_of)
            .find_map(|node| self.rows.iter().position(|row| row.node == node))
    }

    pub(super) fn selected_node(&self) -> Option<&TreeNode> {
        self.nodes.get(self.rows.get(self.selected)?.node)
    }

    pub(super) fn select(&mut self, row: usize) {
        self.selected = row.min(self.rows.len().saturating_sub(1));
        self.follows_selection = true;
        self.was_moved = true;
    }

    pub(super) fn fold_or_go_up(&mut self) {
        let Some((row, node)) = self
            .rows
            .get(self.selected)
            .and_then(|row| Some((row, self.nodes.get(row.node)?)))
        else {
            return;
        };
        if row.is_foldable && !row.is_folded {
            let id = node.id;
            self.set_folded(id, true);
        } else if let Some(above) = node.parent.and_then(|parent| self.row_showing(parent)) {
            self.select(above);
        }
    }

    pub(super) fn unfold_or_go_down(&mut self) {
        let Some(row) = self.rows.get(self.selected) else {
            return;
        };
        if !row.is_folded {
            if row.is_foldable {
                self.select(self.selected + 1);
            }
        } else if let Some(node) = self.nodes.get(row.node) {
            let id = node.id;
            self.set_folded(id, false);
        }
    }

    pub(super) fn toggle_fold(&mut self) {
        let selected = self.rows.get(self.selected).map(|row| row.is_folded);
        if let Some((is_folded, id)) = selected.zip(self.selected_node().map(|node| node.id)) {
            self.set_folded(id, !is_folded);
        }
    }

    pub(crate) fn clear_search(&mut self) {
        self.change_rows(|view| view.search.clear());
    }

    fn set_folded(&mut self, id: RowId, folded: bool) {
        self.was_moved = true;
        self.change_rows(|view| {
            if folded {
                view.folded.insert(id);
            } else {
                view.folded.remove(&id);
            }
        });
    }
}
