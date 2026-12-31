use acpc_protocol::orchestration::{LEAD_ON_BOARD, USER_ON_BOARD};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use rust_i18n::t;

use super::board_state::SharedBoard;
use crate::strings::{app, boards as strings};
use crate::tui_app::markdown::wrap_segments;
use crate::tui_app::selection::RenderedLine;
use crate::tui_app::state::{TuiState, Usage};
use crate::tui_app::text_sanitize::sanitize_single_line;
use crate::tui_app::theme::{ok_color, text_muted_style};
use crate::tui_app::worker_display::{worker_mark, worker_urgency};
use crate::tui_app::worker_tree::WorkerNode;
use crate::worker_status::WorkerStatus;

const NAME_OF_SWARM_BOARD: &str = "swarm";
const MARK_WIDTH: usize = 4;

pub(crate) fn board_title(name: &str) -> String {
    let own_name = name
        .strip_prefix(NAME_OF_SWARM_BOARD)
        .filter(|rest| rest.is_empty() || rest.starts_with('-'))
        .map_or(name, |rest| rest.trim_start_matches('-'));
    let title = t!(strings::TITLE);
    if own_name.is_empty() {
        title.into_owned()
    } else {
        format!("{title} {}", sanitize_single_line(own_name))
    }
}

pub(crate) fn member_name(state: &TuiState, member: &str) -> String {
    match member {
        LEAD_ON_BOARD => t!(app::LEAD_LABEL).into_owned(),
        USER_ON_BOARD => t!(strings::YOU).into_owned(),
        _ => {
            let mut workers = state.streaming.workers.values();
            let node = workers.find(|node| node.session_id == member);
            sanitize_single_line(node.map_or(member, |node| &node.name))
        }
    }
}

pub(crate) fn post_count(board: &SharedBoard) -> String {
    match board.posts.len() {
        1 => t!(strings::ONE_POST).into_owned(),
        count => t!(strings::POSTS, count = count).into_owned(),
    }
}

fn worker_count(board: &SharedBoard) -> String {
    match board.workers.len() {
        1 => t!(strings::ONE_WORKER).into_owned(),
        count => t!(strings::WORKERS, count = count).into_owned(),
    }
}

fn workers_of<'a>(
    state: &'a TuiState,
    board: &'a SharedBoard,
) -> impl Iterator<Item = &'a WorkerNode> + Clone {
    state
        .streaming
        .workers
        .values()
        .filter(|node| board.workers.contains(&node.session_id))
}

pub(crate) fn board_mark(state: &TuiState, board: &SharedBoard) -> (&'static str, Color) {
    let workers = workers_of(state, board);
    let most_urgent = workers
        .clone()
        .min_by_key(|node| worker_urgency(state, node));
    let is_over = workers.clone().all(|node| node.status.terminal());
    let mut workers = workers;
    let any_done = workers.any(|node| node.status == WorkerStatus::Done);
    match most_urgent {
        Some(node) if !(is_over && any_done) => worker_mark(state, node),
        _ => (WorkerStatus::Done.glyph(), ok_color()),
    }
}

pub(crate) fn board_totals(state: &TuiState, board: &SharedBoard) -> Vec<String> {
    let usages = workers_of(state, board).map(|node| &node.usage);
    let is_member = |session: &str| board.workers.contains(session);
    let with_their_own_cost =
        workers_of(state, board).filter(|node| !is_member(&node.parent_session_id));
    let tokens: u64 = usages.filter_map(Usage::used).sum();
    let tokens = (tokens > 0).then(|| t!(strings::TOKENS_IN_CONTEXT, count = tokens).into_owned());
    [worker_count(board), post_count(board)]
        .into_iter()
        .chain(tokens)
        .chain(Usage::total_costs(
            with_their_own_cost.map(|node| &node.usage),
        ))
        .collect()
}

pub(crate) fn swarm_lines(state: &TuiState, name: &str, width: usize) -> Vec<RenderedLine> {
    let Some(board) = state.streaming.boards.get(name) else {
        return Vec::new();
    };
    let (glyph, color) = board_mark(state, board);
    let mark_style = Style::default().fg(color).add_modifier(Modifier::BOLD);
    let facts = [board_title(name), worker_count(board), post_count(board)];
    let facts = facts.iter().map(String::as_str);
    wrap_segments(facts, width.saturating_sub(MARK_WIDTH))
        .into_iter()
        .enumerate()
        .map(|(row, text)| {
            let mark = if row == 0 {
                format!("  {glyph} ")
            } else {
                " ".repeat(MARK_WIDTH)
            };
            RenderedLine::plain(
                Line::from(vec![
                    Span::styled(mark, mark_style),
                    Span::styled(text.clone(), text_muted_style()),
                ]),
                text,
                MARK_WIDTH,
                (row > 0).then_some(" "),
            )
            .with_board(name)
        })
        .collect()
}

pub(crate) fn swarm_markdown(state: &TuiState, name: &str) -> Option<String> {
    let board = state.streaming.boards.get(name)?;
    let facts = [board_title(name), worker_count(board), post_count(board)];
    Some(format!("· {}", facts.join(" · ")))
}

pub(crate) fn recipients(board: &SharedBoard) -> Vec<Option<String>> {
    [None, Some(LEAD_ON_BOARD.to_owned())]
        .into_iter()
        .chain(board.workers.iter().cloned().map(Some))
        .collect()
}

pub(crate) fn recipient_label(state: &TuiState, to: Option<&str>) -> String {
    let Some(member) = to else {
        return t!(strings::TO_EVERYONE).into_owned();
    };
    let mut workers = state.streaming.workers.values();
    let is_working = if member == LEAD_ON_BOARD {
        state.session.active_turn.is_some()
    } else {
        workers.any(|node| node.session_id == member && !node.status.terminal())
    };
    let label = if is_working {
        strings::TO_WORKING
    } else {
        strings::TO_NOT_WORKING
    };
    t!(label, name = member_name(state, member)).into_owned()
}
