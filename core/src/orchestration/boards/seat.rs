use acpc_protocol::orchestration::{
    BoardOperation, LEAD_ON_BOARD, MessageSubagentStatus, PostedToBoard, Tier,
};
use serde_json::{Value, json};

use super::Boards;
use super::instructions::show_unread;
use crate::local_events::boards::NewBoardPost;
use crate::orchestration::control::{ActiveContext, ControlShared};
use crate::orchestration::projection::{publish, scoped};
use crate::orchestration::redaction::redact_text;

#[derive(Clone)]
pub(crate) struct BoardSeat {
    pub boards: Boards,
    pub board: String,
    pub member: String,
    pub delegates: bool,
}

impl ControlShared {
    pub(crate) fn take_board_seat(&self, seat: BoardSeat) {
        let _ = self.board.set(seat);
    }

    pub(crate) fn board_seat(&self) -> Option<&BoardSeat> {
        self.board.get()
    }

    pub(crate) async fn use_board(
        &self,
        active: &ActiveContext,
        operation: BoardOperation,
    ) -> Result<String, String> {
        let seat = self
            .board_seat()
            .ok_or_else(|| format!("Unknown tool: {}", operation.action()))?;
        match operation {
            BoardOperation::Read { after } => {
                seat.boards
                    .read_as_member(&seat.board, &seat.member, after)
                    .await
            }
            BoardOperation::Post { text, to } => {
                let post = NewBoardPost {
                    from: seat.member.clone(),
                    to,
                    text: self.without_secrets(&text),
                };
                let (posted, update) = seat
                    .boards
                    .post(&seat.board, post)
                    .await
                    .map_err(|refused| refused.for_agents())?;
                publish_board_update(active, update.to_update()).await;
                let arrived = self.take_added_text().await;
                let unread = seat.boards.unread_posts(&seat.board, &seat.member).await;
                let answer = answer_to_post(&posted, unread.map_or(0, |unread| unread.len()))
                    .map_err(|error| error.to_string())?;
                Ok(std::iter::once(answer)
                    .chain(arrived)
                    .collect::<Vec<_>>()
                    .join("\n\n"))
            }
        }
    }

    pub(crate) async fn post_as_lead(
        &self,
        active: &ActiveContext,
        board: &str,
        message: &str,
    ) -> Result<String, String> {
        let boards = lead_boards(active).ok_or_else(|| format!("unknown board '{board}'"))?;
        let post = NewBoardPost {
            from: LEAD_ON_BOARD.to_owned(),
            to: Vec::new(),
            text: self.without_secrets(message),
        };
        let (posted, update) = boards
            .post(board, post)
            .await
            .map_err(|refused| refused.for_agents())?;
        publish_board_update(active, update.to_update()).await;
        let mut answer = boards.read_as_lead(board).await?;
        answer.insert("status".to_owned(), json!(MessageSubagentStatus::Delivered));
        answer.insert("number".to_owned(), json!(posted.number));
        Ok(Value::Object(answer).to_string())
    }

    pub(crate) async fn new_board_posts_for_lead(&self) -> Option<String> {
        let active = self.state.lock().await.active.clone()?;
        match lead_boards(&active)?.new_posts_for_lead().await {
            Ok(posts) => posts,
            Err(error) => {
                crate::diagnostics::log_error(
                    "orchestration",
                    "board_posts_not_loaded",
                    format!("{error:#}"),
                    &crate::diagnostics::LogFields::new(),
                );
                None
            }
        }
    }

    fn without_secrets(&self, text: &str) -> String {
        redact_text(text, &[self.token.clone(), self.endpoint().location])
    }
}

fn answer_to_post(posted: &PostedToBoard, unread: usize) -> serde_json::Result<String> {
    let mut answer = serde_json::from_value(serde_json::to_value(posted)?)?;
    show_unread(&mut answer, unread);
    serde_json::to_string(&answer)
}

fn lead_boards(active: &ActiveContext) -> Option<&Boards> {
    active
        .config
        .boards
        .as_ref()
        .filter(|_| active.tier == Tier::Lead)
}

pub(crate) async fn publish_board_update(active: &ActiveContext, update: Value) {
    let _ = publish(&active.sender, scoped(&active.config.root_scope, update)).await;
}
