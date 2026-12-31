use acpc_protocol::orchestration::BoardPost;

use super::Boards;
use super::instructions::pushed_post;
use super::refusal::storage_failed;

pub(crate) struct PushedPost {
    pub(super) boards: Boards,
    pub(super) board: String,
    pub(super) member: String,
    pub(super) post: BoardPost,
}

impl PushedPost {
    pub(crate) async fn shown_if_unread(&self) -> Option<String> {
        let unread = self.boards.unread_posts(&self.board, &self.member).await;
        if unread.is_some_and(|unread| !unread.contains(&self.post.number)) {
            return None;
        }
        pushed_post(&self.board, &self.post).ok()
    }

    pub(crate) async fn received(&self) {
        let Boards {
            store, session_id, ..
        } = &self.boards;
        let marked = store
            .mark_board_post_received(session_id, &self.board, self.post.number, &self.member)
            .await;
        if let Err(error) = marked {
            storage_failed(&error);
        }
    }
}
