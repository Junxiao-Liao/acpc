use acpc_protocol::orchestration::{BoardPart, BoardUpdate, LEAD_ON_BOARD, Tier, USER_ON_BOARD};

use super::{ActiveContext, ControlShared, SubagentAssignmentRecord};
use crate::local_events::boards::BoardJoined;
use crate::orchestration::boards::{board_opened, publish_board_update};

pub(super) fn is_reserved_on_boards(handle: &str) -> bool {
    [LEAD_ON_BOARD, USER_ON_BOARD].contains(&handle)
}

pub(super) async fn board_for(
    shared: &ControlShared,
    active: &ActiveContext,
    requested: Option<String>,
    resumed: Option<&SubagentAssignmentRecord>,
) -> Result<Option<String>, String> {
    let config = &active.config;
    if requested.is_some() && (config.boards.is_none() || active.tier != Tier::Lead) {
        return Err("boards are not available here; omit 'board'".to_owned());
    }
    if config.boards.is_none() {
        return Ok(None);
    }
    let kept = match resumed {
        Some(record) => config
            .store
            .board_of_assignment(&record.handle)
            .await
            .map_err(|_| "subagent assignment ledger unavailable".to_owned())?,
        None => None,
    };
    if let (Some(kept), Some(requested)) = (&kept, &requested)
        && kept != requested
    {
        return Err(format!("a resumed assignment keeps its board '{kept}'"));
    }
    let board = kept
        .or(requested)
        .or_else(|| shared.board_seat().map(|parent| parent.board.clone()))
        .or_else(|| config.board_of_turn.clone());
    match resumed {
        Some(record) if board.is_some() && is_reserved_on_boards(&record.handle) => Err(format!(
            "'{}' cannot join a board because of its name; start a new assignment",
            record.handle
        )),
        _ => Ok(board),
    }
}

pub(super) async fn announce_members(
    active: &ActiveContext,
    joined: Vec<BoardJoined>,
) -> Result<Vec<String>, String> {
    let mut notes = Vec::new();
    for BoardJoined {
        board,
        member,
        first_member,
    } in joined
    {
        if first_member {
            announce(active, &board, BoardPart::Opened).await;
            let lead_knows = active.config.board_of_turn.as_ref() == Some(&board);
            if active.tier == Tier::Lead && !lead_knows {
                notes.push(board_opened(&board).map_err(|error| format!("{error:#}"))?);
            }
        }
        announce(active, &board, BoardPart::Joined { member }).await;
    }
    Ok(notes)
}

async fn announce(active: &ActiveContext, board: &str, part: BoardPart) {
    let update = BoardUpdate {
        board: board.to_owned(),
        part,
    };
    publish_board_update(active, update.to_update()).await;
}
