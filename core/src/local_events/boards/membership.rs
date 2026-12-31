use std::collections::BTreeSet;

use acpc_protocol::orchestration::{Board, LEAD_ON_BOARD, ToolRights};
use uuid::Uuid;

use super::super::database::{LocalEventStore, immediate_transaction, now_ms};
use super::super::orm::{BoardMemberRow, BoardPostRow, BoardRow};
use super::super::subagent_assignments::SubagentAssignmentRecord;

pub(crate) struct StartedAssignment {
    pub record: SubagentAssignmentRecord,
    pub tool_rights: ToolRights,
    pub board: Option<String>,
}

pub(crate) struct BoardJoined {
    pub board: String,
    pub member: String,
    pub first_member: bool,
}

impl LocalEventStore {
    pub(crate) async fn board_of_assignment(&self, handle: &str) -> anyhow::Result<Option<String>> {
        let mut db = self.db();
        let member = BoardMemberRow::filter_by_handle(handle.to_owned())
            .first()
            .exec(&mut db)
            .await?;
        let Some(member) = member else {
            return Ok(None);
        };
        let board = BoardRow::filter_by_board_id(member.board_id)
            .first()
            .exec(&mut db)
            .await?;
        Ok(board.map(|board| board.name))
    }

    pub(crate) async fn open_new_board(
        &self,
        session_id: &str,
        base: &str,
    ) -> anyhow::Result<String> {
        let session_id = session_id.to_owned();
        let base = base.to_owned();
        self.write_exclusively(async move |mut db| {
            let mut transaction = immediate_transaction(&mut db).await?;
            let taken = boards_of(&mut transaction, &session_id).await?;
            let name = std::iter::once(base.clone())
                .chain((2u64..).map(|number| format!("{base}-{number}")))
                .find(|name| taken.iter().all(|board| board.name != *name))
                .unwrap_or(base);
            create_board(&mut transaction, &session_id, &name).await?;
            transaction.commit().await?;
            Ok(name)
        })
        .await
    }

    pub async fn boards(&self, logical_session_id: Uuid) -> anyhow::Result<Vec<Board>> {
        let mut db = self.db();
        let rows = boards_of(&mut db, &logical_session_id.to_string()).await?;
        let mut boards = Vec::with_capacity(rows.len());
        for row in rows {
            let posts =
                BoardPostRow::filter(BoardPostRow::fields().board_id().eq(row.board_id.clone()))
                    .order_by(BoardPostRow::fields().number().desc())
                    .first()
                    .exec(&mut db)
                    .await?;
            boards.push(Board {
                members: members_of(&mut db, &row.board_id).await?,
                name: row.name,
                posts: posts.map_or(0, |post| u64::try_from(post.number).unwrap_or(0)),
            });
        }
        Ok(boards)
    }

    pub(crate) async fn board_members(
        &self,
        session_id: &str,
        name: &str,
    ) -> anyhow::Result<Option<Vec<String>>> {
        let mut db = self.db();
        match board_named(&mut db, session_id, name).await? {
            Some(board) => members_of(&mut db, &board.board_id).await.map(Some),
            None => Ok(None),
        }
    }
}

pub(in crate::local_events) async fn join_board(
    executor: &mut dyn toasty::Executor,
    session_id: &str,
    handle: &str,
    name: &str,
) -> anyhow::Result<Option<BoardJoined>> {
    let board_id = match board_named(&mut *executor, session_id, name).await? {
        Some(board) => board.board_id,
        None => create_board(&mut *executor, session_id, name).await?,
    };
    let member = BoardMemberRow::filter_by_handle(handle.to_owned())
        .first()
        .exec(&mut *executor)
        .await?;
    if member.is_some() {
        return Ok(None);
    }
    let first_member = members_of(&mut *executor, &board_id).await? == [LEAD_ON_BOARD];
    BoardMemberRow::create()
        .handle(handle.to_owned())
        .board_id(board_id)
        .read_up_to(0)
        .exec(&mut *executor)
        .await?;
    Ok(Some(BoardJoined {
        board: name.to_owned(),
        member: handle.to_owned(),
        first_member,
    }))
}

async fn create_board(
    executor: &mut dyn toasty::Executor,
    session_id: &str,
    name: &str,
) -> anyhow::Result<String> {
    let board_id = Uuid::new_v4().to_string();
    BoardRow::create()
        .board_id(board_id.clone())
        .session_id(session_id.to_owned())
        .name(name.to_owned())
        .lead_read_up_to(0)
        .created_at_ms(now_ms()?)
        .exec(executor)
        .await?;
    Ok(board_id)
}

async fn boards_of(
    executor: &mut dyn toasty::Executor,
    session_id: &str,
) -> anyhow::Result<Vec<BoardRow>> {
    let mut rows = BoardRow::filter(BoardRow::fields().session_id().eq(session_id.to_owned()))
        .exec(executor)
        .await?;
    rows.sort_by(|left, right| {
        (left.created_at_ms, &left.name).cmp(&(right.created_at_ms, &right.name))
    });
    Ok(rows)
}

pub(super) async fn board_named(
    executor: &mut dyn toasty::Executor,
    session_id: &str,
    name: &str,
) -> anyhow::Result<Option<BoardRow>> {
    let boards = boards_of(executor, session_id).await?;
    Ok(boards.into_iter().find(|board| board.name == name))
}

pub(super) async fn members_of(
    executor: &mut dyn toasty::Executor,
    board_id: &str,
) -> anyhow::Result<Vec<String>> {
    let rows = BoardMemberRow::filter(BoardMemberRow::fields().board_id().eq(board_id.to_owned()))
        .exec(executor)
        .await?;
    let handles: BTreeSet<String> = rows.into_iter().map(|row| row.handle).collect();
    Ok(std::iter::once(LEAD_ON_BOARD.to_owned())
        .chain(handles)
        .collect())
}
