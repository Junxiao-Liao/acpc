use acpc_protocol::events::Event;
use acpc_protocol::orchestration::{Board, BoardPosts, PostedToBoard, USER_ON_BOARD};
use rust_i18n::t;

use super::LiveSession;
use crate::local_events::boards::NewBoardPost;
use crate::orchestration::strings::NO_SUCH_BOARD;

impl LiveSession {
    pub async fn boards(&self) -> anyhow::Result<Vec<Board>> {
        self.inner.store.boards(self.inner.logical_session_id).await
    }

    pub async fn read_board(&self, board: &str, after: u64) -> anyhow::Result<BoardPosts> {
        let session = self.inner.logical_session_id;
        let read = self.inner.store.read_board(session, board, after).await?;
        read.ok_or_else(|| anyhow::anyhow!(t!(NO_SUCH_BOARD, board = board).to_string()))
    }

    pub async fn post_to_board(
        &self,
        board: &str,
        text: String,
        to: Vec<String>,
    ) -> anyhow::Result<PostedToBoard> {
        let post = NewBoardPost {
            from: USER_ON_BOARD.to_owned(),
            to,
            text,
        };
        let (posted, update) = self
            .inner
            .boards
            .post(board, post)
            .await
            .map_err(|refused| anyhow::anyhow!(refused.for_people()))?;
        let session = self.inner.logical_session_id;
        let event = Event::OrchestrationUpdate {
            session_id: session.to_string(),
            update: update.to_update(),
        };
        self.inner.store.append(session, event).await?;
        Ok(posted)
    }
}
