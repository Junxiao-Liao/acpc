use crate::tui_app::state::TuiState;
use crate::tui_app::worker_tree::{WorkerKey, WorkerNode};

const DEEPEST_INDENT: usize = 4;
const MOST_PARENTS_FOLLOWED: usize = 8;

#[derive(Clone, PartialEq, Eq)]
pub(crate) enum WorkersRow {
    Board(String),
    Worker(WorkerKey),
}

struct WorkerWithDescendants<'a> {
    board: Option<&'a String>,
    workers: Vec<(WorkerKey, usize)>,
}

impl TuiState {
    pub(crate) fn workers_rows(&self) -> Vec<(WorkersRow, usize)> {
        let groups = self.workers_with_descendants();
        let mut shown_boards: Vec<&String> = Vec::new();
        let mut rows = Vec::new();
        for group in &groups {
            match group.board {
                Some(board) if shown_boards.contains(&board) => {}
                Some(board) => {
                    shown_boards.push(board);
                    rows.push((WorkersRow::Board(board.clone()), 1));
                    let members = groups.iter().filter(|other| other.board == Some(board));
                    rows.extend(members.flat_map(|member| member.rows(1)));
                }
                None => rows.extend(group.rows(0)),
            }
        }
        let without_known_workers = self.streaming.boards.keys();
        rows.extend(
            without_known_workers
                .filter(|board| !shown_boards.contains(board))
                .map(|board| (WorkersRow::Board(board.clone()), 1)),
        );
        rows
    }

    fn workers_with_descendants(&self) -> Vec<WorkerWithDescendants<'_>> {
        let mut groups: Vec<WorkerWithDescendants<'_>> = Vec::new();
        for key in self.workers_by_urgency() {
            let Some(node) = self.streaming.workers.get(&key) else {
                continue;
            };
            let board = self.board_of_worker(&node.session_id);
            let depth = self.worker_depth(node);
            match groups.last_mut() {
                Some(group) if depth > 1 => {
                    group.board = group.board.or(board);
                    group.workers.push((key, depth));
                }
                _ => groups.push(WorkerWithDescendants {
                    board,
                    workers: vec![(key, depth)],
                }),
            }
        }
        groups
    }

    fn board_of_worker(&self, session_id: &str) -> Option<&String> {
        let mut boards = self.streaming.boards.iter();
        let found = boards.find(|(_, board)| board.workers.contains(session_id));
        found.map(|(name, _)| name)
    }

    fn worker_depth(&self, node: &WorkerNode) -> usize {
        let parent_of = |node: &&WorkerNode| {
            let mut workers = self.streaming.workers.values();
            let parent = node.parent_session_id.as_str();
            workers.find(|worker| worker.session_id == parent)
        };
        std::iter::successors(Some(node), parent_of)
            .take(MOST_PARENTS_FOLLOWED)
            .count()
    }

    pub(crate) fn move_workers_selection(&mut self, delta: isize) {
        let rows = self.workers_rows();
        let last = rows.len().saturating_sub(1);
        let current = rows
            .iter()
            .position(|(row, _)| self.streaming.selected_workers_row.as_ref() == Some(row));
        let next = match current {
            Some(index) => index.saturating_add_signed(delta).min(last),
            None if delta < 0 => last,
            None => 0,
        };
        self.streaming.selected_workers_row = rows.into_iter().nth(next).map(|(row, _)| row);
    }

    pub(crate) fn selected_workers_row(&mut self) -> Option<WorkersRow> {
        let rows = self.workers_rows();
        let selected = self.streaming.selected_workers_row.take();
        self.streaming.selected_workers_row = selected
            .filter(|selected| rows.iter().any(|(row, _)| row == selected))
            .or_else(|| rows.into_iter().next().map(|(row, _)| row));
        self.streaming.selected_workers_row.clone()
    }
}

impl WorkerWithDescendants<'_> {
    fn rows(&self, below_board: usize) -> impl Iterator<Item = (WorkersRow, usize)> {
        self.workers.iter().map(move |(key, depth)| {
            let depth = (depth + below_board).min(DEEPEST_INDENT);
            (WorkersRow::Worker(key.clone()), depth)
        })
    }
}
