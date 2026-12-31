use std::collections::BTreeSet;

use acpc_protocol::orchestration::{
    BoardPart, BoardPost, BoardPosts, BoardUpdate, LEAD_ON_BOARD, PostedToBoard, USER_ON_BOARD,
    validate_board_post,
};
use serde_json::{Map, Value, json};

use super::Boards;
use super::instructions::{new_posts_section, push_limit_reached, pushed_post, shown_posts};
use super::refusal::{PostRefused, storage_failed};
use crate::local_events::boards::NewBoardPost;
use crate::prompts;

const HANDLE_PREFIX: &str = "board:";

pub(crate) fn board_of_handle(handle: &str) -> Option<&str> {
    handle.strip_prefix(HANDLE_PREFIX)
}

impl Boards {
    pub(crate) async fn post(
        &self,
        board: &str,
        post: NewBoardPost,
    ) -> Result<(PostedToBoard, BoardUpdate), PostRefused> {
        validate_board_post(&post.text).map_err(PostRefused::Text)?;
        let members = self
            .store
            .board_members(&self.session_id, board)
            .await
            .map_err(|error| storage_failed(&error))?
            .ok_or_else(|| PostRefused::UnknownBoard(board.to_owned()))?;
        let to = recipients(&members, &post)?;
        let stored = self
            .store
            .add_board_post(&self.session_id, board, NewBoardPost { to, ..post })
            .await
            .map_err(|error| storage_failed(&error))?
            .ok_or_else(|| PostRefused::UnknownBoard(board.to_owned()))?;
        let mut posted = PostedToBoard {
            number: stored.number,
            ..PostedToBoard::default()
        };
        if !stored.to.is_empty() {
            self.push_to_recipients(board, &stored, &mut posted).await?;
        }
        let update = BoardUpdate {
            board: board.to_owned(),
            part: BoardPart::Post(stored),
        };
        Ok((posted, update))
    }

    async fn push_to_recipients(
        &self,
        board: &str,
        post: &BoardPost,
        posted: &mut PostedToBoard,
    ) -> Result<(), PostRefused> {
        if post.from != USER_ON_BOARD && !self.may_push_another(&post.from) {
            posted.note = push_limit_reached().ok();
            return Ok(());
        }
        let message = pushed_post(board, post).map_err(|error| storage_failed(&error))?;
        for member in &post.to {
            let group = if self.push(member, &message).await {
                &mut posted.pushed
            } else {
                &mut posted.finished
            };
            group.push(member.clone());
        }
        self.store
            .mark_board_post_pushed(&self.session_id, board, post.number, &posted.pushed)
            .await
            .map_err(|error| storage_failed(&error))
    }

    pub(crate) async fn read_as_member(
        &self,
        board: &str,
        member: &str,
        after: Option<u64>,
    ) -> Result<String, String> {
        let read = self.read_as(board, member, after).await?;
        let mut shown = shown_posts_with_note(&read);
        shown.insert("members".to_owned(), json!(read.members));
        Ok(Value::Object(shown).to_string())
    }

    pub(crate) async fn read_as_lead(&self, board: &str) -> Result<Map<String, Value>, String> {
        let read = self.read_as(board, LEAD_ON_BOARD, None).await?;
        Ok(shown_posts_with_note(&read))
    }

    pub(crate) async fn new_posts_for_lead(&self) -> anyhow::Result<Option<String>> {
        let session = uuid::Uuid::parse_str(&self.session_id)?;
        let mut items = Vec::new();
        for board in self.store.boards(session).await? {
            let read = self
                .store
                .read_board_as(&self.session_id, &board.name, LEAD_ON_BOARD, None)
                .await?;
            if let Some(read) = read.filter(|read| !read.posts.is_empty()) {
                let mut shown = shown_posts(&read);
                shown.insert("board".to_owned(), json!(board.name));
                items.push(Value::Object(shown).to_string());
            }
        }
        if items.is_empty() {
            return Ok(None);
        }
        new_posts_section(&items).map(Some)
    }

    async fn read_as(
        &self,
        board: &str,
        reader: &str,
        after: Option<u64>,
    ) -> Result<BoardPosts, String> {
        self.store
            .read_board_as(&self.session_id, board, reader, after)
            .await
            .map_err(|error| storage_failed(&error).for_agents())?
            .ok_or_else(|| PostRefused::UnknownBoard(board.to_owned()).for_agents())
    }
}

fn shown_posts_with_note(read: &BoardPosts) -> Map<String, Value> {
    let mut shown = shown_posts(read);
    if !read.posts.is_empty() {
        shown.insert("note".to_owned(), json!(prompts::BOARD_POSTS_ARE_DATA));
    }
    shown
}

fn recipients(members: &[String], post: &NewBoardPost) -> Result<Vec<String>, PostRefused> {
    let to: BTreeSet<&String> = post.to.iter().collect();
    let others: Vec<&str> = members
        .iter()
        .map(String::as_str)
        .filter(|member| *member != post.from)
        .collect();
    let unknown: Vec<&str> = to
        .iter()
        .map(|name| name.as_str())
        .filter(|name| !others.contains(name))
        .collect();
    if unknown.is_empty() {
        return Ok(to.into_iter().cloned().collect());
    }
    Err(PostRefused::NotMembers {
        unknown: unknown.join(", "),
        members: others.join(", "),
    })
}
