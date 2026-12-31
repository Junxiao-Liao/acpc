use std::collections::{BTreeMap, BTreeSet};

use acpc_protocol::orchestration::{BoardPost, BoardPosts, LEAD_ON_BOARD};
use uuid::Uuid;

use super::super::database::{LocalEventStore, immediate_transaction, now_ms};
use super::super::orm::{BoardMemberRow, BoardPostRecipientRow, BoardPostRow, BoardRow};
use super::membership::{board_named, members_of};

#[derive(Clone, Copy)]
struct PageLimits {
    posts: usize,
    bytes: usize,
}

const PAGE_FOR_AGENTS: PageLimits = PageLimits {
    posts: 20,
    bytes: 16 * 1024,
};
const PAGE_FOR_PEOPLE: PageLimits = PageLimits {
    posts: 200,
    bytes: 512 * 1024,
};

pub(crate) struct NewBoardPost {
    pub from: String,
    pub to: Vec<String>,
    pub text: String,
}

struct StoredPost {
    post: BoardPost,
    received_by: Vec<String>,
}

impl LocalEventStore {
    pub(crate) async fn add_board_post(
        &self,
        session_id: &str,
        board: &str,
        post: NewBoardPost,
    ) -> anyhow::Result<Option<BoardPost>> {
        let session_id = session_id.to_owned();
        let board = board.to_owned();
        self.write_exclusively(async move |mut db| {
            let mut transaction = immediate_transaction(&mut db).await?;
            let Some(board) = board_named(&mut transaction, &session_id, &board).await? else {
                transaction.rollback().await?;
                return Ok(None);
            };
            let number = last_number(&mut transaction, &board.board_id).await? + 1;
            let posted_at_ms = now_ms()?;
            BoardPostRow::create()
                .board_id(board.board_id.clone())
                .number(number)
                .author(post.from.clone())
                .text(post.text.clone())
                .posted_at_ms(posted_at_ms)
                .exec(&mut transaction)
                .await?;
            for member in &post.to {
                BoardPostRecipientRow::create()
                    .board_id(board.board_id.clone())
                    .number(number)
                    .member(member.clone())
                    .pushed(false)
                    .exec(&mut transaction)
                    .await?;
            }
            transaction.commit().await?;
            Ok(Some(BoardPost {
                number: u64::try_from(number).unwrap_or(0),
                from: post.from,
                to: post.to,
                text: post.text,
                posted_at_ms,
            }))
        })
        .await
    }

    pub(crate) async fn mark_board_post_received(
        &self,
        session_id: &str,
        board: &str,
        number: u64,
        member: &str,
    ) -> anyhow::Result<()> {
        let session_id = session_id.to_owned();
        let board = board.to_owned();
        let member = member.to_owned();
        let number = i64::try_from(number)?;
        self.write_exclusively(async move |mut db| {
            let mut transaction = immediate_transaction(&mut db).await?;
            if let Some(board) = board_named(&mut transaction, &session_id, &board).await? {
                BoardPostRecipientRow::filter_by_board_id_and_number_and_member(
                    board.board_id,
                    number,
                    member,
                )
                .update()
                .pushed(true)
                .exec(&mut transaction)
                .await?;
            }
            transaction.commit().await?;
            Ok(())
        })
        .await
    }

    pub(crate) async fn unread_board_posts(
        &self,
        session_id: &str,
        board: &str,
        reader: &str,
    ) -> anyhow::Result<BTreeSet<u64>> {
        let mut db = self.db();
        let Some(board) = board_named(&mut db, session_id, board).await? else {
            return Ok(BTreeSet::new());
        };
        let read_up_to = read_position(&mut db, &board, reader).await?;
        Ok(stored_posts(&mut db, &board.board_id)
            .await?
            .iter()
            .filter(|stored| is_unread_for(reader, read_up_to, stored))
            .map(|stored| stored.post.number)
            .collect())
    }

    pub(crate) async fn read_board_as(
        &self,
        session_id: &str,
        board: &str,
        reader: &str,
        after: Option<u64>,
    ) -> anyhow::Result<Option<BoardPosts>> {
        let session_id = session_id.to_owned();
        let board = board.to_owned();
        let reader = reader.to_owned();
        self.write_exclusively(async move |mut db| {
            let mut transaction = immediate_transaction(&mut db).await?;
            let Some(board) = board_named(&mut transaction, &session_id, &board).await? else {
                transaction.rollback().await?;
                return Ok(None);
            };
            let read_up_to = read_position(&mut transaction, &board, &reader).await?;
            let stored = stored_posts(&mut transaction, &board.board_id).await?;
            let last = stored.last().map_or(0, |stored| stored.post.number);
            let skipped = stored.iter().any(|stored| {
                after.is_some_and(|after| stored.post.number <= after)
                    && is_unread_for(&reader, read_up_to, stored)
            });
            let wanted = stored
                .into_iter()
                .filter(|stored| match after {
                    Some(after) => stored.post.number > after,
                    None => is_unread_for(&reader, read_up_to, stored),
                })
                .map(|stored| stored.post)
                .collect();
            let (posts, more) = first_page(wanted, PAGE_FOR_AGENTS);
            let seen = match posts.last() {
                Some(post) if more > 0 => post.number,
                _ => last,
            };
            if seen > read_up_to && !skipped {
                save_read_position(&mut transaction, &board, &reader, seen).await?;
            }
            let members = members_of(&mut transaction, &board.board_id).await?;
            transaction.commit().await?;
            Ok(Some(BoardPosts {
                members,
                posts,
                more,
            }))
        })
        .await
    }

    pub async fn read_board(
        &self,
        logical_session_id: Uuid,
        board: &str,
        after: u64,
    ) -> anyhow::Result<Option<BoardPosts>> {
        let mut db = self.db();
        let Some(board) = board_named(&mut db, &logical_session_id.to_string(), board).await?
        else {
            return Ok(None);
        };
        let posts = stored_posts(&mut db, &board.board_id)
            .await?
            .into_iter()
            .map(|stored| stored.post)
            .filter(|post| post.number > after)
            .collect();
        let (posts, more) = first_page(posts, PAGE_FOR_PEOPLE);
        Ok(Some(BoardPosts {
            members: members_of(&mut db, &board.board_id).await?,
            posts,
            more,
        }))
    }
}

fn is_unread_for(reader: &str, read_up_to: u64, stored: &StoredPost) -> bool {
    stored.post.number > read_up_to
        && stored.post.from != reader
        && !stored.received_by.iter().any(|member| member == reader)
}

fn first_page(posts: Vec<BoardPost>, limits: PageLimits) -> (Vec<BoardPost>, u64) {
    let fitting = posts
        .iter()
        .take(limits.posts)
        .scan(0usize, |bytes, post| {
            *bytes += post.text.len();
            Some(*bytes)
        })
        .take_while(|bytes| *bytes <= limits.bytes)
        .count();
    let more = posts.len().saturating_sub(fitting) as u64;
    (posts.into_iter().take(fitting).collect(), more)
}

async fn last_number(executor: &mut dyn toasty::Executor, board_id: &str) -> anyhow::Result<i64> {
    let last = BoardPostRow::filter(BoardPostRow::fields().board_id().eq(board_id.to_owned()))
        .order_by(BoardPostRow::fields().number().desc())
        .first()
        .exec(executor)
        .await?;
    Ok(last.map_or(0, |post| post.number))
}

async fn stored_posts(
    executor: &mut dyn toasty::Executor,
    board_id: &str,
) -> anyhow::Result<Vec<StoredPost>> {
    let recipients = BoardPostRecipientRow::filter(
        BoardPostRecipientRow::fields()
            .board_id()
            .eq(board_id.to_owned()),
    )
    .exec(&mut *executor)
    .await?;
    let mut by_number: BTreeMap<i64, Vec<BoardPostRecipientRow>> = BTreeMap::new();
    for recipient in recipients {
        by_number
            .entry(recipient.number)
            .or_default()
            .push(recipient);
    }
    let rows = BoardPostRow::filter(BoardPostRow::fields().board_id().eq(board_id.to_owned()))
        .order_by(BoardPostRow::fields().number().asc())
        .exec(executor)
        .await?;
    Ok(rows
        .into_iter()
        .map(|row| {
            let recipients = by_number.remove(&row.number).unwrap_or_default();
            StoredPost {
                received_by: recipients
                    .iter()
                    .filter(|recipient| recipient.pushed)
                    .map(|recipient| recipient.member.clone())
                    .collect(),
                post: BoardPost {
                    number: u64::try_from(row.number).unwrap_or(0),
                    from: row.author,
                    to: recipients
                        .into_iter()
                        .map(|recipient| recipient.member)
                        .collect(),
                    text: row.text,
                    posted_at_ms: row.posted_at_ms,
                },
            }
        })
        .collect())
}

async fn read_position(
    executor: &mut dyn toasty::Executor,
    board: &BoardRow,
    reader: &str,
) -> anyhow::Result<u64> {
    if reader == LEAD_ON_BOARD {
        return Ok(u64::try_from(board.lead_read_up_to).unwrap_or(0));
    }
    let member = BoardMemberRow::filter_by_handle(reader.to_owned())
        .first()
        .exec(executor)
        .await?;
    Ok(member.map_or(0, |member| u64::try_from(member.read_up_to).unwrap_or(0)))
}

async fn save_read_position(
    executor: &mut dyn toasty::Executor,
    board: &BoardRow,
    reader: &str,
    seen: u64,
) -> anyhow::Result<()> {
    let seen = i64::try_from(seen)?;
    if reader == LEAD_ON_BOARD {
        BoardRow::filter_by_board_id(board.board_id.clone())
            .update()
            .lead_read_up_to(seen)
            .exec(executor)
            .await?;
    } else {
        BoardMemberRow::filter_by_handle(reader.to_owned())
            .update()
            .read_up_to(seen)
            .exec(executor)
            .await?;
    }
    Ok(())
}
