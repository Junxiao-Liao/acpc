use std::collections::{BTreeMap, BTreeSet};

use acpc_protocol::orchestration::{BoardPart, BoardPost, BoardUpdate, LEAD_ON_BOARD};
use serde_json::Value;

use crate::tui_app::editor::ComposerEditor;
use crate::tui_app::state::{TranscriptItem, TuiState};

type PostOrder = (i64, u64);

#[derive(Default)]
pub(crate) struct BoardDraft {
    pub to: Option<String>,
    pub message: ComposerEditor,
}

#[derive(Default)]
pub(crate) struct SharedBoard {
    pub workers: BTreeSet<String>,
    pub posts: BTreeMap<PostOrder, BoardPost>,
    pub takes_posts: bool,
    pub draft: BoardDraft,
}

pub(crate) struct StoredBoard {
    pub name: String,
    pub members: Vec<String>,
    pub posts: Vec<BoardPost>,
}

impl SharedBoard {
    fn add_members(&mut self, members: impl IntoIterator<Item = String>) {
        let workers = members.into_iter().filter(|name| name != LEAD_ON_BOARD);
        self.workers.extend(workers);
    }

    fn add_posts(&mut self, posts: impl IntoIterator<Item = BoardPost>) {
        self.posts.extend(
            posts
                .into_iter()
                .map(|post| ((post.posted_at_ms, post.number), post)),
        );
    }
}

pub(crate) fn apply_board_update(state: &mut TuiState, update: &Value, live: bool) {
    let Some(BoardUpdate { board: name, part }) = BoardUpdate::from_update(update) else {
        return;
    };
    let board = state.streaming.boards.entry(name.clone()).or_default();
    board.takes_posts |= live;
    match part {
        BoardPart::Opened => {}
        BoardPart::Joined { member } => board.add_members([member]),
        BoardPart::Post(post) => board.add_posts([post]),
    }
    let row = TranscriptItem::Swarm(name);
    if state.streaming.transcript.contains(&row) {
        state.bump_transcript();
    } else {
        state.push_row(row);
    }
}

pub(crate) fn add_stored_boards(state: &mut TuiState, stored: Vec<StoredBoard>) {
    let used = stored.into_iter().filter(|board| {
        let has_workers = board.members.iter().any(|name| name != LEAD_ON_BOARD);
        has_workers || !board.posts.is_empty()
    });
    for read in used {
        let board = state.streaming.boards.entry(read.name).or_default();
        board.takes_posts = true;
        board.add_members(read.members);
        board.add_posts(read.posts);
    }
    state.bump_transcript();
}

pub(crate) fn add_boards_of_history(state: &mut TuiState, boards: BTreeMap<String, SharedBoard>) {
    for (name, read) in boards {
        let board = state.streaming.boards.entry(name).or_default();
        board.add_members(read.workers);
        board.add_posts(read.posts.into_values());
    }
}
