use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

use axum::http::StatusCode;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use uuid::Uuid;

use super::strings::{CHAT_TURN_ALREADY_RUNNING, HOSTED_CHAT_RUNTIME_BUSY};
use crate::ApiError;

type ActiveTurns = Arc<Mutex<BTreeSet<(String, Uuid)>>>;

#[derive(Clone)]
pub(super) struct TurnAdmission {
    slots: Arc<Semaphore>,
    active: ActiveTurns,
}

impl Default for TurnAdmission {
    fn default() -> Self {
        Self {
            slots: Arc::new(Semaphore::new(4)),
            active: Arc::new(Mutex::new(BTreeSet::new())),
        }
    }
}

pub(super) struct TurnPermit {
    _slot: OwnedSemaphorePermit,
    active: ActiveTurns,
    key: (String, Uuid),
}

impl TurnAdmission {
    pub(super) fn try_acquire(&self, owner: &str, chat: Uuid) -> Result<TurnPermit, ApiError> {
        let key = (owner.to_owned(), chat);
        let mut active = self
            .active
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if active.contains(&key) {
            return Err(ApiError(StatusCode::CONFLICT, CHAT_TURN_ALREADY_RUNNING));
        }
        let slot = self
            .slots
            .clone()
            .try_acquire_owned()
            .map_err(|_| ApiError(StatusCode::TOO_MANY_REQUESTS, HOSTED_CHAT_RUNTIME_BUSY))?;
        active.insert(key.clone());
        Ok(TurnPermit {
            _slot: slot,
            active: self.active.clone(),
            key,
        })
    }
}

impl Drop for TurnPermit {
    fn drop(&mut self) {
        self.active
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(&self.key);
    }
}
