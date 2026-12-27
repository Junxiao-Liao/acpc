use std::sync::Weak;
use std::time::Duration;

use tokio::sync::watch;
use tokio::time::Instant;

use super::sessions::{Chat, Inner};

const TIME_BETWEEN_SEARCHES_FOR_ROOM: Duration = Duration::from_secs(2);
const QUIET_WHILE_OPEN: Duration = Duration::from_secs(10 * 60);

impl Inner {
    async fn take_one_that_gives_way(&self) -> Option<Chat> {
        let now = Instant::now();
        let mut chats = self.chats_seen_now(|_| true).await;
        chats.sort_by_key(|seen| (seen.is_followed, seen.last_used));
        for seen in chats {
            let quiet = now.duration_since(seen.last_used) >= QUIET_WHILE_OPEN;
            if !seen.session.is_idle().await {
                self.note_use(seen.id, now).await;
            } else if !seen.is_followed || quiet {
                let mut sessions = self.sessions.lock().await;
                return sessions
                    .get(&seen.id)
                    .is_some_and(|chat| chat.last_used == seen.last_used)
                    .then(|| sessions.remove(&seen.id))
                    .flatten();
            }
        }
        None
    }
}

pub(super) async fn make_room_when_somebody_waits(
    mut somebody_waits: watch::Receiver<bool>,
    chats: Weak<Inner>,
) {
    while somebody_waits.wait_for(|waits| *waits).await.is_ok() {
        let Some(chats) = chats.upgrade() else {
            return;
        };
        let given_up = chats.take_one_that_gives_way().await;
        if let Some(chat) = given_up {
            let owner = chat.owner.clone();
            chat.stop().await;
            chats.live.notify(&owner);
        }
        drop(chats);
        tokio::time::sleep(TIME_BETWEEN_SEARCHES_FOR_ROOM).await;
    }
}
