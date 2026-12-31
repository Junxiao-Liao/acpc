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
    pub(crate) async fn shown_if_unread(
        &self,
        arriving: impl Iterator<Item = &Self>,
    ) -> Option<String> {
        let unread = self.boards.unread_posts(&self.board, &self.member).await;
        let others_unread = match unread {
            Some(unread) if !unread.contains(&self.post.number) => return None,
            Some(mut unread) => {
                unread.remove(&self.post.number);
                for post in arriving.filter(|post| post.board == self.board) {
                    unread.remove(&post.post.number);
                }
                unread.len()
            }
            None => 0,
        };
        pushed_post(&self.board, &self.post, others_unread).ok()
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
