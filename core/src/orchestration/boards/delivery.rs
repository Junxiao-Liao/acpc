use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

use acpc_protocol::orchestration::{AssignmentLifecycle, LEAD_ON_BOARD, MessageSubagentStatus};
use tokio::sync::mpsc;
use tokio::sync::mpsc::error::SendError;

use super::PushedPost;
use crate::local_events::LocalEventStore;
use crate::orchestration::control::{AssignmentEntry, ControlShared};
use crate::research::{Added, AddedText};

const SWARM_BOARD: &str = "swarm";
pub(super) const PUSHED_POSTS_PER_RUN: usize = 10;

#[derive(Clone)]
pub(crate) struct Boards {
    pub(super) store: LocalEventStore,
    pub(super) session_id: Arc<str>,
    live: Arc<Mutex<LiveMembers>>,
}

#[derive(Default)]
struct LiveMembers {
    workers: HashMap<String, Weak<ControlShared>>,
    lead: Option<Arc<AddedText>>,
    pushed_posts: HashMap<String, usize>,
}

pub(crate) struct LiveInbox {
    lifecycle: AssignmentLifecycle,
    follow_up: Arc<AddedText>,
    steer_tx: Option<mpsc::UnboundedSender<Added>>,
}

impl LiveInbox {
    pub(crate) fn of(entry: &AssignmentEntry) -> Option<Self> {
        entry.live().then(|| Self {
            lifecycle: entry.state,
            follow_up: Arc::clone(&entry.follow_up),
            steer_tx: entry.steer_tx.clone(),
        })
    }

    pub(crate) fn deliver(&self, added: impl Into<Added>) -> Option<MessageSubagentStatus> {
        let added = added.into();
        if self.lifecycle == AssignmentLifecycle::Queued {
            return self
                .follow_up
                .add(added)
                .then_some(MessageSubagentStatus::Queued);
        }
        let not_steered = match &self.steer_tx {
            Some(steer) => steer.send(added).err().map(|SendError(added)| added),
            None => Some(added),
        };
        not_steered
            .is_none_or(|added| self.follow_up.add(added))
            .then_some(MessageSubagentStatus::Delivered)
    }
}

impl Boards {
    pub(crate) fn new(store: LocalEventStore, session_id: &str) -> Self {
        Self {
            store,
            session_id: session_id.into(),
            live: Arc::default(),
        }
    }

    pub(crate) async fn open_for_swarm(&self) -> anyhow::Result<String> {
        self.store
            .open_new_board(&self.session_id, SWARM_BOARD)
            .await
    }

    pub(crate) fn worker_started(&self, handle: &str, parent: &Arc<ControlShared>) {
        let mut live = self.live();
        live.workers
            .insert(handle.to_owned(), Arc::downgrade(parent));
        live.pushed_posts.remove(handle);
    }

    pub(crate) fn lead_started(&self, added_text: Arc<AddedText>) {
        let mut live = self.live();
        live.lead = Some(added_text);
        live.pushed_posts.remove(LEAD_ON_BOARD);
    }

    pub(crate) fn lead_finished(&self) {
        self.live().lead = None;
    }

    pub(super) fn may_push_another(&self, author: &str) -> bool {
        let mut live = self.live();
        let pushed = live.pushed_posts.entry(author.to_owned()).or_default();
        let allowed = *pushed < PUSHED_POSTS_PER_RUN;
        *pushed += usize::from(allowed);
        allowed
    }

    pub(super) async fn push(&self, post: PushedPost) -> bool {
        if post.member == LEAD_ON_BOARD {
            let lead = self.live().lead.clone();
            return lead.is_some_and(|added_text| added_text.add(post));
        }
        let parent = self
            .live()
            .workers
            .get(&post.member)
            .and_then(Weak::upgrade);
        let Some(parent) = parent else {
            return false;
        };
        let inbox = {
            let state = parent.state.lock().await;
            state.assignments.get(&post.member).and_then(LiveInbox::of)
        };
        inbox.is_some_and(|inbox| inbox.deliver(post).is_some())
    }

    fn live(&self) -> MutexGuard<'_, LiveMembers> {
        self.live.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
